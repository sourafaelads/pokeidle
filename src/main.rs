#![windows_subsystem = "windows"]
//! PokeIdle Hub — 4 contas do PokeIdle numa janela só, cada uma com login isolado.

mod discord;
mod twitch;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::{Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

/// Versão com Kick só quando compilado com `--features kick`.
/// Twitch e Kick no mesmo app (desde a v0.50 não existe mais exe separado da Kick).
const KICK: bool = true;

const TOOLBAR_H: f64 = 38.0; // altura lógica da barra
const OFFSCREEN: i32 = -30000; // onde ficam as contas "escondidas" (continuam rodando)

// Flags do motor (WebView2/Edge) para nunca congelar abas fora de foco.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion,IntensiveWakeUpThrottling \
--disable-background-timer-throttling --disable-renderer-backgrounding \
--disable-backgrounding-occluded-windows --autoplay-policy=no-user-gesture-required";

#[derive(Serialize, Deserialize, Clone)]
struct Config {
    url: String,
    contas: Vec<String>,
    zoom_grade: f64,
    zoom_normal: f64,
    mutar: bool,
    #[serde(default = "yes")]
    flags_extras: bool,
    /// Grade mostra só o painel "Modo Economia" de cada conta, ampliado.
    #[serde(default = "yes")]
    grade_foco: bool,
    /// Largura (em px de página) que o jogo "acha" que tem no modo grade.
    #[serde(default = "largura")]
    largura_layout: f64,
    /// Um motor só (WebView2) para tudo, com um perfil por conta = muito menos RAM.
    #[serde(default = "yes")]
    motor_unico: bool,
    /// Contas fora da vista param de DESENHAR (o jogo continua rodando) = menos CPU.
    #[serde(default = "yes")]
    pausar_desenho: bool,
    /// Pede ao motor para enxugar a memória das contas fora da vista.
    /// Desligado por padrão: pode fazer o jogo "reconectar" e cair no aviso de conta aberta em outro lugar.
    #[serde(default)]
    memoria_baixa: bool,
    /// Canais oficiais: cada conta conectada na Twitch entra no chat de todos eles.
    #[serde(default = "canais_padrao")]
    canais: Vec<String>,
    /// IDs de extensões do Chrome/Brave para carregar nas contas (copiadas do Brave/Chrome instalado).
    #[serde(default = "extensoes_padrao")]
    extensoes: Vec<String>,
    /// Mostra o resumo no Discord ("Jogando ...") — precisa do Discord aberto no PC.
    #[serde(default = "yes")]
    discord: bool,
    #[serde(default = "discord_id_padrao")]
    discord_id: String,
    /// Nick no Discord: "mostrar", "borrar" (ph••••) ou "esconder" (Conta 2)
    #[serde(default = "nick_padrao")]
    discord_nick: String,
    /// segundos para trocar de conta no Discord
    #[serde(default = "intervalo_padrao")]
    discord_intervalo: u64,
    /// emoji antes do nick no Discord ("" = nenhum)
    #[serde(default = "emoji_padrao")]
    discord_emoji: String,
    /// Canais oficiais da Kick (o app abre a live dos que estiverem ao vivo)
    #[serde(default = "kick_canais_padrao")]
    kick_canais: Vec<String>,
    /// Quantas lives da Kick manter abertas por conta conectada (cada uma ~150-250 MB)
    #[serde(default = "um")]
    kick_lives: usize,
    /// Máximo de lives da Kick abertas ao mesmo tempo por conta (padrão 1; 0 = todas as que estiverem ao vivo)
    #[serde(default = "um")]
    kick_max: usize,
    /// Botão do Instagram do autor no meio da barra (false = esconder)
    #[serde(default = "yes")]
    mostrar_insta: bool,
    /// Repositório do GitHub consultado ao abrir para avisar de versão nova ("" = não consultar)
    #[serde(default = "repo_padrao")]
    repo_github: String,
    /// Avisa quando as pokébolas marcadas no automático somarem menos que isto (0 = não avisar)
    #[serde(default = "dez_mil")]
    alerta_bola: u64,
    /// Avisa quando as poções marcadas no automático somarem menos que isto (0 = não avisar)
    #[serde(default = "dez_mil")]
    alerta_pocao: u64,
    /// Lives com vídeo ligadas, iguais para todas as contas: "twitch:canal" ou "kick:canal" (padrão: nenhuma)
    #[serde(default)]
    lives: Vec<String>,
    /// Entrar também no chat da Twitch (modo antigo, sem vídeo). Padrão: desligado
    #[serde(default)]
    chat_twitch: bool,
    /// Partes da grade escondidas pelo ✏️ Personalizar (ex.: "best", "stat:xp treinador", "imgs")
    #[serde(default)]
    grade_oculta: Vec<String>,
}

fn dez_mil() -> u64 { 10_000 }

/// Formata 12345 como "12.345".
fn milhar(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() { if k > 0 && (s.len() - k) % 3 == 0 { out.push('.'); } out.push(ch); }
    out
}

/// Itens do automático (bola/poção) abaixo do limite: ["Ultra Ball 8.512", ...]
fn itens_baixos(v: &serde_json::Value, lim_bola: u64, lim_pocao: u64) -> Vec<String> {
    let mut out = Vec::new();
    for (k, lim) in [("ball", lim_bola), ("pot", lim_pocao)] {
        if lim == 0 { continue; }
        let Some(arr) = v.get("uso").and_then(|u| u.get(k)).and_then(|a| a.as_array()) else { continue };
        if arr.is_empty() { continue; } // automático desligado
        let total: u64 = arr.iter().map(|c| c.get("q").and_then(|q| q.as_u64()).unwrap_or(0)).sum();
        if total >= lim { continue; }
        // nomes das que ainda têm estoque (se todas acabaram, todas)
        let com = |so_com: bool| -> Vec<&str> { arr.iter().filter(|c| !so_com || c.get("q").and_then(|q| q.as_u64()).unwrap_or(0) > 0)
            .filter_map(|c| c.get("n").and_then(|n| n.as_str())).filter(|n| !n.is_empty()).collect() };
        let nomes = if total > 0 { com(true) } else { com(false) };
        let nome = if nomes.is_empty() { if k == "ball" { "Pokébola".to_string() } else { "Poção".to_string() } } else { nomes.join(" + ") };
        out.push(format!("{} {}", nome, milhar(total)));
    }
    out
}

const INSTA: &str = "sourafaelads";
/// Versão deste app (compare com a "tag" da Release no GitHub, ex.: v0.37)
const VERSAO: &str = "0.52";
/// Repositório onde saem as versões novas (Releases)
const REPO_PADRAO: &str = "sourafaelads/pokeidle";
fn repo_padrao() -> String { REPO_PADRAO.into() }

fn ver_num(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches(['v', 'V']).split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect()
}


fn um() -> usize { 1 }
fn kick_canais_padrao() -> Vec<String> {
    ["axt", "rodil", "guaxilol1", "yetz", "patopapao2", "clovaobengalalol", "biscoitao", "matta", "cogu",
     "tftoddy", "luccatv", "techzz", "dersin2k",
     "mecmeno", "faturetosl", "yulla", "surskity"].iter().map(|s| s.to_string()).collect()
}

/// A conta está logada na Kick (neste perfil)?
fn kick_logged(wv: &WebView) -> bool {
    wv.cookies_for_url("https://kick.com/").map(|cs| cs.iter().any(|c| c.name() == "session_token" && c.value().len() > 10)).unwrap_or(false)
}


fn emoji_padrao() -> String { "🧢".into() }

fn intervalo_padrao() -> u64 { 60 }

fn nick_padrao() -> String { "mostrar".into() }

fn discord_id_padrao() -> String { "1560507776709566525".into() }

/// "Charizard" -> https://play.pokemonshowdown.com/sprites/ani/charizard.gif
fn showdown_sprite(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    if lower.is_empty() { return String::new(); }
    let mut id = String::new();
    for c in lower.chars() {
        let c = match c { 'á'|'à'|'â'|'ã'|'ä' => 'a', 'é'|'è'|'ê'|'ë' => 'e', 'í'|'ì'|'î'|'ï' => 'i', 'ó'|'ò'|'ô'|'õ'|'ö' => 'o', 'ú'|'ù'|'û'|'ü' => 'u', 'ç' => 'c', '♀' => 'f', '♂' => 'm', x => x };
        if c.is_ascii_alphanumeric() { id.push(c); }
    }
    // formas Mega: "Mega Charizard X" -> charizard-megax
    if let Some(rest) = id.strip_prefix("mega") {
        if !rest.is_empty() && rest != "nium" {
            let (base, suf) = if rest.ends_with('x') || rest.ends_with('y') { (&rest[..rest.len() - 1], &rest[rest.len() - 1..]) } else { (rest, "") };
            id = format!("{}-mega{}", base, suf);
        }
    }
    format!("https://play.pokemonshowdown.com/sprites/ani/{}.gif", id)
}

fn mask_nick(n: &str, mode: &str, i: usize) -> String {
    match mode {
        "esconder" => format!("Conta {}", i + 1),
        "borrar" => {
            let c: Vec<char> = n.chars().collect();
            let keep: String = c.iter().take(2).collect();
            format!("{}{}", keep, "•".repeat(c.len().saturating_sub(2).max(3)))
        }
        _ => n.to_string(),
    }
}

fn pnum(s: &str) -> f64 {
    let t: String = s.split('/').next().unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
    let neg = t.starts_with('−') || t.starts_with('-');
    let t = t.trim_start_matches(['−', '-', '+']).replace('.', "").replace(',', ".");
    let v: f64 = t.parse().unwrap_or(0.0);
    if neg { -v } else { v }
}

fn short(v: f64) -> String {
    let (a, sign) = (v.abs(), if v < 0.0 { "−" } else { "+" });
    let s = if a >= 1e9 { format!("{:.1}B", a / 1e9) } else if a >= 1e6 { format!("{:.1}M", a / 1e6) } else if a >= 1e3 { format!("{:.0}k", a / 1e3) } else { format!("{:.0}", a) };
    format!("{}{}", sign, s.replace('.', ","))
}

/// Discord, uma conta por vez:
///   imagem: Pokémon em campo (mouse: "Charizard Nv 95 · Nota 3,256")
///   linha 1: "treinador · Nv 95"   linha 2: "📍 Forretress · nível 80"
///   ícone pequeno: pokébola (mouse: "3,1M XP/h · +27k/h")   relógio: contagem até upar
fn presence_from(stats: &[Option<serde_json::Value>], names: &[String], mode: &str, rot: usize, emoji: &str) -> Option<discord::Presence> {
    let str_of = |v: &serde_json::Value, path: &[&str]| -> String {
        let mut cur = v;
        for k in path { match cur.get(*k) { Some(x) => cur = x, None => return String::new() } }
        cur.as_str().unwrap_or("").trim().to_string()
    };
    let ativos: Vec<usize> = (0..stats.len())
        .filter(|&i| stats[i].as_ref().and_then(|v| v.get("ok")).and_then(|x| x.as_bool()) == Some(true))
        .collect();
    if ativos.is_empty() { return None; }
    let i = ativos[rot % ativos.len()];
    let v = stats[i].as_ref()?;
    let (mut xp, mut lucro) = (0.0f64, 0.0f64);
    for st in v.get("stats").and_then(|x| x.as_array()).into_iter().flatten() {
        let l = st.get("l").and_then(|x| x.as_str()).unwrap_or("").to_uppercase();
        let r = pnum(st.get("r").and_then(|x| x.as_str()).unwrap_or(""));
        if l.contains("TREINADOR") { xp = r; } else if l.contains("LUCRO") { lucro = r; }
    }
    let nick = mask_nick(names.get(i).map(|x| x.as_str()).unwrap_or(""), mode, i);
    let lvl = str_of(v, &["pl", "lvl"]);
    let nick = if emoji.trim().is_empty() { nick } else { format!("{} {}", emoji.trim(), nick) };
    let details = if lvl.is_empty() { nick } else { format!("{} · Nv {}", nick, lvl) };
    let hunt = str_of(v, &["hunt"]);
    let alvo = hunt.split('·').next().unwrap_or("").trim().to_string(); // "Ancient Pupitar · nível 150" -> "Ancient Pupitar"
    let pk = str_of(v, &["pk", "name"]);
    let pkl = str_of(v, &["pk", "lvl"]);
    let meu = if pk.is_empty() { String::new() } else if pkl.is_empty() { pk.clone() } else { format!("{} Nv {}", pk, pkl) };
    let state = match (meu.is_empty(), alvo.is_empty()) {
        (false, false) => format!("{} ⚔️ {}", meu, alvo),
        (false, true) => meu.clone(),
        (true, false) => format!("⚔️ {}", alvo),
        _ => "Caçando".to_string(),
    };
    let nota = str_of(v, &["pk", "n"]);
    let mut large_text = pk.clone();
    if !pkl.is_empty() { large_text += &format!(" Nv {}", pkl); }
    if !nota.is_empty() { large_text += &format!(" · Nota {}", nota); }
    let anim = showdown_sprite(&pk);
    let img: Vec<String> = if anim.is_empty() { vec![] } else { vec![anim.clone(), anim.replace("/sprites/ani/", "/sprites/gen5/").replace(".gif", ".png")] };
    // relógio = tempo da sessão de hunt do jogo ("1:12:34")
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let sess: u64 = str_of(v, &["timer"]).split(':').fold(0u64, |a, x| a * 60 + x.trim().parse::<u64>().unwrap_or(0));
    let start = if sess > 0 { Some(now.saturating_sub(sess)) } else { None };
    Some(discord::Presence {
        details,
        state,
        large_image: img,
        large_text,
        small_image: "https://play.pokemonshowdown.com/sprites/itemicons/poke-ball.png".into(),
        small_text: format!("{} XP/h · {}/h", short(xp).trim_start_matches('+'), short(lucro)),
        end: None,
        start,
    })
}

fn extensoes_padrao() -> Vec<String> {
    vec![
        "mhnplloljgchpfpcpbhmcokmnefodjnh".into(), // /hunt for PokeIdle
        "olccbpdjdkbfgondiiaicmlifhbcggmk".into(), // Rotom Sniper
        "lhfeijlnlbglakplddjgbaopgcdfkcmm".into(), // Smart Market (preços do Mercado)
    ]
}



fn canais_padrao() -> Vec<String> {
    ["ClovaoBengala", "aXtLOL", "Rodil", "matta", "Biscoitao", "cogu", "Guaxilol1",
     "LuccaTV", "faasii", "PatoPapao", "TFToddy", "Techzz", "dersin2k", "FaturetoSL",
     "mecmeno", "DenisSniderTV", "yulla"].iter().map(|s| s.to_string()).collect()
}

/// Canais que saíram da parceria: são tirados também de configs antigos.
const CANAIS_REMOVIDOS: &[&str] = &["surskity11"]; // Surskity saiu só da Twitch (voltou na Kick)

fn yes() -> bool { true }
fn largura() -> f64 { 1920.0 }
fn default_name(i: usize) -> String { format!("Conta {}", i + 1) }

impl Default for Config {
    fn default() -> Self {
        Self {
            url: "https://pokeidle.io/".into(),
            contas: vec!["Conta 1".into(), "Conta 2".into(), "Conta 3".into(), "Conta 4".into()],
            zoom_grade: 0.6,
            zoom_normal: 1.0,
            mutar: true,
            flags_extras: true,
            grade_foco: true,
            largura_layout: 1920.0,
            motor_unico: true,
            pausar_desenho: true,
            memoria_baixa: false,
            canais: canais_padrao(),
            extensoes: extensoes_padrao(),
            discord: true,
            discord_id: discord_id_padrao(),
            discord_nick: nick_padrao(),
            discord_intervalo: intervalo_padrao(),
            discord_emoji: emoji_padrao(),
            kick_canais: kick_canais_padrao(),
            kick_lives: 1,
            kick_max: 1,
            mostrar_insta: true,
            repo_github: repo_padrao(),
            alerta_bola: dez_mil(),
            alerta_pocao: dez_mil(),
            lives: Vec::new(),
            chat_twitch: false,
            grade_oculta: Vec::new(),
        }
    }
}

// ---------- diagnóstico: log.txt ao lado do .exe ----------
static LOG: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);
static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
fn log_init() {
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(base_dir);
    if let Ok(f) = std::fs::File::create(dir.join("log.txt")) { *LOG.lock().unwrap() = Some(f); }
    T0.get_or_init(std::time::Instant::now);
}
fn log(msg: &str) {
    use std::io::Write;
    let t = T0.get().map(|t| t.elapsed().as_millis()).unwrap_or(0);
    if let Ok(mut g) = LOG.lock() { if let Some(f) = g.as_mut() { let _ = writeln!(f, "[{:>8}ms] {}", t, msg); let _ = f.flush(); } }
}
macro_rules! logf { ($($a:tt)*) => { log(&format!($($a)*)) } }

// ---------- lives com vídeo (Twitch e Kick) ----------
/// "twitch:Canal" -> ("twitch", "canal")
fn live_parts(key: &str) -> Option<(&'static str, String)> {
    let (p, c) = key.split_once(':')?;
    let c: String = c.trim().to_lowercase().chars().filter(|x| x.is_ascii_alphanumeric() || *x == '_' || *x == '-').collect();
    if c.is_empty() { return None; }
    match p.trim().to_lowercase().as_str() { "twitch" => Some(("twitch", c)), "kick" => Some(("kick", c)), _ => None }
}

/// Script das páginas escondidas que assistem uma live (mudo, qualidade mínima, volta pro canal se for "raidado").
const LIVE_JS: &str = r#"(function(){
  if (window !== window.top || window.__hubLive) return; window.__hubLive = true;
  const PLAT = __PLAT__, CH = __CH__;
  const say = o => { try { window.ipc && window.ipc.postMessage('live:' + JSON.stringify(o)); } catch (_) {} };
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  if (PLAT === 'twitch') { try {
    localStorage.setItem('video-quality', JSON.stringify({ default: '160p30' }));
    localStorage.setItem('video-muted', JSON.stringify({ default: true }));
    localStorage.setItem('volume', '0');
  } catch (_) {} }
  const cur = () => location.pathname.replace(/^\//, '').split('/')[0].toLowerCase();
  // Página "dormindo": enquanto a live está offline, fica num arquivo minúsculo do próprio site (quase sem RAM)
  // e só confere a cada 2 min se o streamer entrou; quando entra, volta pro canal.
  const SLEEP = location.pathname === '/robots.txt';
  async function isLive(){
    try {
      if (PLAT === 'twitch') {
        const r = await fetch('https://gql.twitch.tv/gql', { method: 'POST', headers: { 'Client-Id': 'kimne78kx3ncx6brgo4mv6wki5h1ko' },
          body: JSON.stringify({ query: 'query{user(login:"' + CH + '"){stream{id}}}' }) });
        const j = await r.json(); return !!(j && j.data && j.data.user && j.data.user.stream);
      }
      const r = await fetch('/api/v2/channels/' + CH, { credentials: 'include' }); if (!r.ok) return null;
      const j = await r.json(); return !!(j && j.livestream);
    } catch (_) { return null; }
  }
  function gate(){
    for (const b of document.querySelectorAll('button')) {
      const a = b.getAttribute('data-a-target') || '', t = (b.innerText || '').trim();
      if (/mature|start-watching|content-classification-gate/i.test(a) || /^(start watching|come[cç]ar a assistir|assistir|i'?m 18|tenho 18|aceitar|accept|continuar)/i.test(t)) b.click();
    }
  }
  let lastT = -1;
  function playing(){
    const v = document.querySelector('video'); if (!v) return false;
    v.muted = true; if (v.paused) v.play().catch(() => {});
    const t = v.currentTime, ok = !v.paused && v.readyState >= 2 && t !== lastT; lastT = t; return ok;
  }
  // Kick: escolhe a menor qualidade no menu do player
  let Q = 'auto', qTries = 0;
  const qn = e => { const m = /^\s*(\d{3,4})p/i.exec((e.textContent || '').trim()); return m ? +m[1] : 0; };
  function qOpts(){ return [...document.querySelectorAll('[role=menuitemradio],[role=menuitem],[role=option],li,button,label,div')].filter(e => e.children.length <= 3 && qn(e) && (e.textContent || '').trim().length < 20); }
  async function lowQ(){
    if (PLAT !== 'kick' || Q !== 'auto' || qTries++ > 8 || !document.querySelector('video')) return;
    try {
      const gear = [...document.querySelectorAll('button')].find(b => /settings|configura|quality|qualidade|ajustes/i.test((b.getAttribute('aria-label') || '') + ' ' + (b.title || '')));
      if (!gear) return;
      gear.click(); await sleep(500);
      let opts = qOpts();
      if (!opts.length) {
        const sub = [...document.querySelectorAll('[role=menuitem],button,li,div')].find(e => e.children.length <= 4 && /^(quality|qualidade)/i.test((e.textContent || '').trim()));
        if (sub) { sub.click(); await sleep(500); opts = qOpts(); }
      }
      if (opts.length) { opts.sort((a, b) => qn(a) - qn(b)); opts[0].click(); Q = qn(opts[0]) + 'p'; }
      await sleep(300);
      document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      if (document.activeElement && document.activeElement.blur) document.activeElement.blur();
    } catch (_) {}
  }
  function q(){
    if (PLAT === 'twitch') { try { return String(JSON.parse(localStorage.getItem('video-quality') || '{}').default || '').replace(/30$/, ''); } catch (_) { return ''; } }
    return Q === 'auto' ? '' : Q;
  }
  if (SLEEP) {
    try { document.documentElement.innerHTML = ''; } catch (_) {}
    say({ st: 'offline', q: '' });
    const poll = async () => { const l = await isLive(); if (l === true) location.href = '/' + CH; else say({ st: 'offline', q: '' }); };
    setTimeout(poll, 30000); setInterval(poll, 120000);
    return;
  }
  // iframes (extensões, anúncios, rastreadores) abrem um processo cada: tira todos, a live não precisa
  const killFrames = () => { for (const f of document.querySelectorAll('iframe')) { try { f.src = 'about:blank'; f.remove(); } catch (_) {} } };
  setInterval(killFrames, 3000); setTimeout(killFrames, 1500);
  const T0 = Date.now();
  let prevLive = null, stuck = 0, offN = 0, reloadT = Date.now(), lastSay = '', sayT = 0;
  async function tick(){
    if (cur() !== CH) { location.href = '/' + CH; return; } // raid / redirecionou: volta pro canal
    const live = await isLive();
    // offline por ~1,5 min: vai "dormir" numa página leve até o streamer voltar
    offN = live === false ? offN + 1 : 0;
    if (offN >= 3) { say({ st: 'offline', q: '' }); location.href = '/robots.txt'; return; }
    // a página da live engorda com as horas (chat, emotes, buffers): recarrega a cada 2 h
    if (live === true && Date.now() - T0 > 7200000 && Date.now() - reloadT > 600000) { reloadT = Date.now(); location.reload(); return; }
    gate();
    const p = playing();
    const st = live === false ? 'offline' : (p ? 'ok' : 'carregando');
    stuck = st === 'carregando' ? stuck + 1 : 0;
    const virouLive = prevLive === false && live === true;
    prevLive = live;
    // entrou ao vivo agora, ou está ao vivo mas sem tocar há ~4 min: recarrega (no máximo a cada 10 min)
    if ((virouLive && !p) || (stuck >= 8 && Date.now() - reloadT > 600000)) { reloadT = Date.now(); location.reload(); return; }
    const o = { st, q: q() }, s = JSON.stringify(o);
    if (s !== lastSay || Date.now() - sayT > 120000) { lastSay = s; sayT = Date.now(); say(o); }
  }
  window.__hubDump = function(){ try { window.ipc && window.ipc.postMessage('livedump:' + document.documentElement.outerHTML); } catch (_) {} };
  setInterval(tick, 30000); setTimeout(tick, 8000);
  setInterval(lowQ, 15000); setTimeout(lowQ, 9000);
})();"#;

/// Cria UMA página escondida (no perfil da conta, muda, fora da tela mas "visível" para não pausar) assistindo a live `key`.
#[allow(clippy::too_many_arguments)]
fn make_live_window(i: usize, key: &str, cfg: &Config, contexts: &mut [WebContext], args: &str, ext_on: bool,
                    window: &tao::window::Window, proxy: &tao::event_loop::EventLoopProxy<Msg>) -> Option<WebView> {
    let (plat, ch) = live_parts(key)?;
    let url = if plat == "twitch" { format!("https://www.twitch.tv/{ch}") } else { format!("https://kick.com/{ch}") };
    let js = LIVE_JS.replace("__PLAT__", &serde_json::to_string(plat).unwrap()).replace("__CH__", &serde_json::to_string(&ch).unwrap());
    let b = if cfg.motor_unico {
        WebViewBuilder::new_with_web_context(&mut contexts[0]).with_profile_name(format!("conta{}", i + 1))
    } else {
        WebViewBuilder::new_with_web_context(&mut contexts[i])
    };
    let (p, k) = (proxy.clone(), key.to_string());
    let r = b.with_url(url)
        .with_bounds(rect(OFFSCREEN, 40, 480, 270))
        .with_initialization_script_for_main_only(js, true)
        .with_additional_browser_args(args.to_string())
        .with_browser_extensions_enabled(ext_on)
        .with_ipc_handler(move |req| {
            if let Some(html) = req.body().strip_prefix("livedump:") {
                let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(base_dir);
                let f = dir.join(format!("diagnostico-live-conta{}-{}.html", i + 1, k.replace(':', "-")));
                let r = std::fs::write(&f, html);
                logf!("dump live conta{} {}: {} bytes ({:?})", i + 1, k, html.len(), r.err());
                return;
            }
            if let Some(j) = req.body().strip_prefix("live:") {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(j) { let _ = p.send_event(Msg::LiveStatus(i, k.clone(), v)); }
            }
        })
        .build_as_child(window);
    match r {
        Ok(w) => {
            // página que nunca aparece na tela: pede ao motor para guardar o mínimo de cache
            let _ = w.set_memory_low(true);
            logf!("live conta{}: abriu {}", i + 1, key);
            Some(w)
        }
        Err(e) => { logf!("ERRO live conta{} {}: {:?}", i + 1, key, e); None }
    }
}

type Lives = Vec<Vec<(String, WebView)>>;
type LiveSt = Vec<std::collections::BTreeMap<String, serde_json::Value>>;

/// Abre/fecha as páginas de live de cada conta para bater com `cfg.lives` (só nas plataformas em que a conta está logada).
#[allow(clippy::too_many_arguments)]
fn sync_lives(kk: &mut Lives, lst: &mut LiveSt, cfg: &Config, twlog: &[Option<String>], kklog: &[bool], contexts: &mut [WebContext], args: &str, ext_on: bool,
              window: &tao::window::Window, proxy: &tao::event_loop::EventLoopProxy<Msg>) {
    for i in 0..kk.len() {
        let want: Vec<String> = cfg.lives.iter().filter(|k| match live_parts(k) {
            Some(("twitch", _)) => twlog.get(i).map_or(false, |x| x.is_some()),
            Some(("kick", _)) => kklog.get(i).copied().unwrap_or(false),
            _ => false,
        }).cloned().collect();
        let antes = kk[i].len();
        kk[i].retain(|(k, _)| want.contains(k));
        lst[i].retain(|k, _| want.contains(k));
        if antes != kk[i].len() { logf!("live conta{}: fechou {} página(s)", i + 1, antes - kk[i].len()); }
        for k in &want {
            if !kk[i].iter().any(|(x, _)| x == k) {
                if let Some(w) = make_live_window(i, k, cfg, contexts, args, ext_on, window, proxy) {
                    kk[i].push((k.clone(), w));
                    lst[i].insert(k.clone(), serde_json::json!({ "st": "carregando" }));
                }
            }
        }
    }
}

/// Manda o estado das lives para a grade (por conta) e para o painel 📺 (somado).
fn push_lives(dash: &WebView, panel: Option<&WebView>, kk: &Lives, lst: &LiveSt) {
    let mut soma: std::collections::BTreeMap<String, (u32, u32, u32, u32)> = Default::default(); // ok, carregando, offline, total
    for (i, v) in kk.iter().enumerate() {
        let mut m = serde_json::Map::new();
        for (k, _) in v {
            let st = lst[i].get(k).cloned().unwrap_or(serde_json::json!({ "st": "carregando" }));
            let e = soma.entry(k.clone()).or_default();
            match st.get("st").and_then(|x| x.as_str()).unwrap_or("") { "ok" => e.0 += 1, "offline" => e.2 += 1, _ => e.1 += 1 }
            e.3 += 1;
            m.insert(k.clone(), st);
        }
        let _ = dash.evaluate_script(&format!("window.__lv&&window.__lv({},{})", i, serde_json::Value::Object(m)));
    }
    if let Some(p) = panel {
        let o: serde_json::Map<String, serde_json::Value> = soma.into_iter()
            .map(|(k, (a, b, c, n))| (k, serde_json::json!({ "ok": a, "load": b, "off": c, "n": n }))).collect();
        let _ = p.evaluate_script(&format!("window.__st&&window.__st({})", serde_json::Value::Object(o)));
    }
}

/// Quais destes canais da Twitch estão ao vivo agora (uma consulta só, sem login).
fn twitch_ao_vivo(canais: &[String]) -> Option<Vec<String>> {
    use std::io::{Read, Write};
    let cs: Vec<String> = canais.iter().filter_map(|c| live_parts(&format!("twitch:{c}")).map(|x| x.1)).collect();
    if cs.is_empty() { return Some(Vec::new()); }
    let q: String = cs.iter().enumerate().map(|(k, c)| format!("c{}:user(login:\"{}\"){{stream{{id}}}} ", k, c)).collect();
    let body = serde_json::json!({ "query": format!("query{{{}}}", q) }).to_string();
    let host = "gql.twitch.tv";
    let addr = std::net::ToSocketAddrs::to_socket_addrs(&(host, 443)).ok()?.next()?;
    let tcp = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(8)).ok()?;
    let _ = tcp.set_read_timeout(Some(std::time::Duration::from_secs(8)));
    let mut s = native_tls::TlsConnector::new().ok()?.connect(host, tcp).ok()?;
    let req = format!("POST /gql HTTP/1.0\r\nHost: {host}\r\nClient-Id: kimne78kx3ncx6brgo4mv6wki5h1ko\r\nContent-Type: text/plain;charset=UTF-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
    s.write_all(req.as_bytes()).ok()?;
    let mut buf = Vec::new();
    let _ = s.take(256 * 1024).read_to_end(&mut buf);
    let txt = String::from_utf8_lossy(&buf);
    let v: serde_json::Value = serde_json::from_str(txt.split("\r\n\r\n").nth(1)?.trim()).ok()?;
    let d = v.get("data")?;
    Some(cs.iter().enumerate().filter(|(k, _)| d.get(format!("c{k}")).and_then(|u| u.get("stream")).map_or(false, |x| !x.is_null())).map(|(_, c)| c.clone()).collect())
}

// ---------- 🐞 relatório em 1 clique: vai direto para o canal do Discord do desenvolvedor ----------
/// Endereço do webhook do Discord, gravado só na hora de compilar a versão oficial (não fica no código).
const RELATORIO_URL: Option<&str> = option_env!("HUB_RELATORIO_URL");

fn ultimos_bytes(p: &std::path::Path, max: usize) -> Vec<u8> {
    let b = std::fs::read(p).unwrap_or_default();
    if b.len() > max { b[b.len() - max..].to_vec() } else { b }
}

/// Envia os arquivos para o webhook (multipart). Devolve Ok(()) ou o motivo.
fn enviar_relatorio(url: &str, texto: &str, arquivos: &[(&str, Vec<u8>)]) -> Result<(), String> {
    use std::io::{Read, Write};
    let rest = url.strip_prefix("https://").ok_or("endereço inválido")?;
    let (host, path) = rest.split_once('/').ok_or("endereço inválido")?;
    let path = format!("/{}{}wait=true", path, if path.contains('?') { "&" } else { "?" });
    let b = format!("----hub{}", std::process::id());
    let mut body: Vec<u8> = Vec::new();
    let payload = serde_json::json!({ "content": texto.chars().take(1900).collect::<String>(), "allowed_mentions": { "parse": [] } });
    body.extend(format!("--{b}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{payload}\r\n").as_bytes());
    for (k, (nome, dados)) in arquivos.iter().enumerate() {
        body.extend(format!("--{b}\r\nContent-Disposition: form-data; name=\"files[{k}]\"; filename=\"{nome}\"\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n").as_bytes());
        body.extend(dados);
        body.extend(b"\r\n");
    }
    body.extend(format!("--{b}--\r\n").as_bytes());
    let addr = std::net::ToSocketAddrs::to_socket_addrs(&(host, 443)).map_err(|e| e.to_string())?.next().ok_or("sem internet")?;
    let tcp = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(10)).map_err(|_| "sem conexão".to_string())?;
    let _ = tcp.set_read_timeout(Some(std::time::Duration::from_secs(20)));
    let mut st = native_tls::TlsConnector::new().map_err(|e| e.to_string())?.connect(host, tcp).map_err(|e| e.to_string())?;
    let head = format!("POST {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: PokeIdleHub/{VERSAO}\r\nContent-Type: multipart/form-data; boundary={b}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    st.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
    st.write_all(&body).map_err(|e| e.to_string())?;
    let mut resp = Vec::new();
    let _ = st.take(64 * 1024).read_to_end(&mut resp);
    let r = String::from_utf8_lossy(&resp);
    let code: u32 = r.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    if (200..300).contains(&code) { Ok(()) } else { Err(format!("o servidor respondeu {code}")) }
}

fn report_rect(window: &tao::window::Window) -> Rect {
    let size = window.inner_size();
    let scale = window.scale_factor();
    let tb = (TOOLBAR_H * scale).round() as u32;
    let w = ((380.0 * scale).round() as u32).min(size.width);
    let h = ((330.0 * scale).round() as u32).min(size.height.saturating_sub(tb));
    rect(size.width.saturating_sub(w) as i32, tb as i32, w, h)
}

const REPORT_HTML: &str = r#"<!doctype html><html><head><meta charset="utf-8"><style>
*{box-sizing:border-box}
body{margin:0;background:#141016;color:#e8dfe6;font:13px/1.45 'Segoe UI',system-ui,sans-serif;border-left:1px solid #3a2a35;border-bottom:1px solid #3a2a35;height:100vh;display:flex;flex-direction:column;padding:12px 14px;gap:10px}
header{display:flex;align-items:center}header b{font-size:15px}.sp{flex:1}
button{background:#2a1d25;color:#e8dfe6;border:1px solid #4b3642;border-radius:6px;padding:5px 12px;cursor:pointer;font:inherit}
#go{background:#7b4fd6;border-color:#7b4fd6;color:#fff;font-weight:700;padding:9px;font-size:14px}
#go:disabled{opacity:.6;cursor:wait}
p{margin:0;color:#a58ea0;font-size:12px}
textarea{flex:1;min-height:70px;resize:none;background:#1f171c;color:#e8dfe6;border:1px solid #4b3642;border-radius:8px;padding:8px;font:inherit}
#st{min-height:18px;font-weight:600}.ok{color:#6ee7a0}.err{color:#ff9b9b}
</style></head><body>
<header><b>🐞 Enviar relatório</b><span class="sp"></span><button id="x" title="Fechar (Esc)">✕</button></header>
<p>Vai direto para o desenvolvedor: o registro do app e o uso de RAM. <b>Não vai senha nem login</b> (só o nick das contas).</p>
<textarea id="t" maxlength="1500" placeholder="O que aconteceu? (opcional) Ex.: travou quando abri a grade"></textarea>
<button id="go">Enviar relatório</button>
<div id="st"></div>
<script>
function send(m){window.ipc.postMessage(m);}
var go=document.getElementById('go'), st=document.getElementById('st');
go.onclick=function(){ go.disabled=true; go.textContent='Enviando…'; st.textContent=''; send('reportsend:'+JSON.stringify(document.getElementById('t').value||'')); };
window.__done=function(ok,msg){ go.disabled=false; go.textContent=ok?'Enviar outro':'Tentar de novo'; st.className=ok?'ok':'err'; st.textContent=msg; if(ok) document.getElementById('t').value=''; };
document.getElementById('x').onclick=function(){send('report');};
document.addEventListener('keydown',function(e){ if(e.key==='Escape') send('report'); });
document.getElementById('t').focus();
</script></body></html>"#;

fn lives_rect(window: &tao::window::Window) -> Rect {
    let size = window.inner_size();
    let scale = window.scale_factor();
    let tb = (TOOLBAR_H * scale).round() as u32;
    let w = ((400.0 * scale).round() as u32).min(size.width);
    let h = ((680.0 * scale).round() as u32).min(size.height.saturating_sub(tb));
    rect(size.width.saturating_sub(w) as i32, tb as i32, w, h)
}

const LIVES_HTML: &str = r#"<!doctype html><html><head><meta charset="utf-8"><style>
*{box-sizing:border-box}
body{margin:0;background:#141016;color:#e8dfe6;font:13px/1.4 'Segoe UI',system-ui,sans-serif;border-left:1px solid #3a2a35;height:100vh;display:flex;flex-direction:column;user-select:none}
header{display:flex;align-items:center;gap:8px;padding:10px 12px;border-bottom:1px solid #2a1d25}
header b{font-size:15px}.sp{flex:1}
button{background:#2a1d25;color:#e8dfe6;border:1px solid #4b3642;border-radius:6px;padding:4px 10px;cursor:pointer;font:inherit}
button:hover{background:#3a2a35}
.info{padding:8px 12px;color:#a58ea0;font-size:12px;border-bottom:1px solid #2a1d25}
.info b{color:#ffd58a}
main{overflow:auto;flex:1;padding:2px 10px 12px}
h3{margin:12px 2px 4px;font-size:12px;letter-spacing:.06em;text-transform:uppercase;display:flex;gap:8px;align-items:baseline}
h3 .tw{color:#bf94ff}h3 .kk{color:#53fc18}h3 small{color:#6f5f69;font-weight:400;text-transform:none;letter-spacing:0}
label{display:flex;align-items:center;gap:9px;padding:5px 6px;border-radius:6px;cursor:pointer}
label:hover{background:#1f171c}
input{accent-color:#bf94ff;width:16px;height:16px;margin:0}
.kkl input{accent-color:#53fc18}
.st{margin-left:auto;font-size:11px;color:#6f5f69}
.st.on{color:#ff6b8a;font-weight:700}.st.ok{color:#6ee7a0;font-weight:600}.st.load{color:#ffd58a}
.warn{color:#ffb0b0}
</style></head><body>
<header><b>📺 Lives</b><span class="sp"></span><button id="nn">Desmarcar tudo</button><button id="x" title="Fechar (Esc)">✕</button></header>
<div class="info" id="info"></div>
<main><h3><span class="tw">Twitch</span><small id="twn"></small></h3><div id="tw"></div><h3><span class="kk">Kick</span><small id="kkn"></small></h3><div id="kk" class="kkl"></div></main>
<script>
var D=__DATA__, SEL=new Set(D.sel), ST={}, AO={twitch:null};
function send(m){window.ipc.postMessage(m);}
function el(t,c,x){var e=document.createElement(t); if(c) e.className=c; if(x!=null) e.textContent=x; return e;}
function key(p,c){return p+':'+String(c).toLowerCase();}
function row(p,c){
  var k=key(p,c), l=el('label'), i=el('input'); i.type='checkbox'; i.checked=SEL.has(k);
  i.onchange=function(){ if(i.checked) SEL.add(k); else SEL.delete(k); save(); };
  l.appendChild(i); l.appendChild(document.createTextNode(c)); var s=el('span','st'); s.id='s_'+k; l.appendChild(s); return l;
}
function draw(){ [['twitch','tw'],['kick','kk']].forEach(function(x){ var b=document.getElementById(x[1]); b.textContent=''; D[x[0]].forEach(function(c){ b.appendChild(row(x[0],c)); }); }); upd(); }
function save(){ send('lives:'+JSON.stringify(Array.from(SEL))); upd(); }
function upd(){
  var nt=0,nk=0; SEL.forEach(function(k){ if(k.indexOf('twitch:')===0) nt++; else nk++; });
  var pags=nt*D.ntw+nk*D.nkk, inf=document.getElementById('info'); inf.textContent='';
  if(!SEL.size){ inf.textContent='Nenhuma live ligada. Marque as que quiser: todas as contas conectadas assistem as marcadas (mudo e na menor qualidade).'; }
  else {
    inf.appendChild(el('b',null,String(SEL.size))); inf.appendChild(document.createTextNode(' marcada(s) → '));
    inf.appendChild(el('b',null,String(pags))); inf.appendChild(document.createTextNode(' página(s) com vídeo. Cada uma pesa uns 300–500 MB de RAM.'));
    if((nt&&!D.ntw)||(nk&&!D.nkk)) inf.appendChild(el('div','warn','Falta conectar a '+(nt&&!D.ntw?'Twitch':'Kick')+' nas contas (na grade ▦).'));
  }
  document.getElementById('twn').textContent=D.ntw+' conta(s) conectada(s)';
  document.getElementById('kkn').textContent=D.nkk+' conta(s) conectada(s)';
  ['twitch','kick'].forEach(function(p){ D[p].forEach(function(c){
    var k=key(p,c), s=document.getElementById('s_'+k); if(!s) return; var t='', cl='st', x=ST[k];
    if(SEL.has(k)&&x){ if(x.ok){ t='assistindo '+x.ok+'/'+x.n; cl+=' ok'; } else if(x.off===x.n){ t='offline'; } else { t='abrindo…'; cl+=' load'; } }
    else if(SEL.has(k)){ if(p==='twitch'?D.ntw:D.nkk){ t='abrindo…'; cl+=' load'; } else t='sem conta conectada'; }
    else if(AO[p]&&AO[p].indexOf(String(c).toLowerCase())>=0){ t='● ao vivo'; cl+=' on'; }
    s.textContent=t; s.className=cl;
  }); });
}
window.__st=function(s){ST=s||{}; upd();};
window.__aovivo=function(p,l){AO[p]=l||[]; upd();};
document.getElementById('x').onclick=function(){send('livespanel');};
document.getElementById('nn').onclick=function(){SEL.clear(); save(); draw();};
document.addEventListener('keydown',function(e){ if(e.key==='Escape') send('livespanel'); });
draw();
</script></body></html>"#;


fn base_dir() -> PathBuf {
    let root = std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    let d = root.join("PokeIdleHub");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn ver_key(name: &str) -> Vec<u64> {
    name.split(|c: char| c == '.' || c == '_').map(|p| p.parse().unwrap_or(0)).collect()
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let name = e.file_name();
        if name.to_string_lossy().starts_with('_') { continue; } // "_metadata" é da loja; extensão descompactada não aceita
        let (src, dst) = (e.path(), to.join(&name));
        if e.file_type()?.is_dir() { copy_dir(&src, &dst)?; } else { std::fs::copy(&src, &dst)?; }
    }
    Ok(())
}

/// Procura as extensões instaladas no Brave/Chrome e copia a versão mais nova para a pasta do app.
/// Retorna a pasta-raiz (cada subpasta = 1 extensão), ou None se nada foi encontrado.
fn prepare_extensions(ids: &[String]) -> Option<PathBuf> {
    if ids.is_empty() { return None; }
    let local = PathBuf::from(std::env::var("LOCALAPPDATA").ok()?);
    let roots = [
        local.join("BraveSoftware").join("Brave-Browser").join("User Data"),
        local.join("Google").join("Chrome").join("User Data"),
        local.join("Microsoft").join("Edge").join("User Data"),
    ];
    let dest_root = base_dir().join("extensoes");
    let mut any = false;
    for id in ids {
        // acha a versão mais nova em qualquer perfil de qualquer navegador
        let mut best: Option<(Vec<u64>, PathBuf, String)> = None;
        for r in &roots {
            let Ok(profiles) = std::fs::read_dir(r) else { continue };
            for p in profiles.flatten() {
                let ext = p.path().join("Extensions").join(id);
                let Ok(vers) = std::fs::read_dir(&ext) else { continue };
                for v in vers.flatten() {
                    let name = v.file_name().to_string_lossy().to_string();
                    if !v.path().join("manifest.json").is_file() { continue; }
                    let k = ver_key(&name);
                    if best.as_ref().map_or(true, |b| k > b.0) { best = Some((k, v.path(), name)); }
                }
            }
        }
        let dest = dest_root.join(id);
        match best {
            Some((_, src, ver)) => {
                let marker = dest.join(".versao");
                let cur = std::fs::read_to_string(&marker).unwrap_or_default();
                if cur.trim() != ver || !dest.join("manifest.json").is_file() {
                    let _ = std::fs::remove_dir_all(&dest);
                    match copy_dir(&src, &dest) {
                        Ok(_) => { let _ = std::fs::write(&marker, &ver); logf!("extensao {}: copiada versao {} de {:?}", id, ver, src); }
                        Err(e) => { logf!("extensao {}: erro ao copiar: {}", id, e); continue; }
                    }
                } else {
                    logf!("extensao {}: versao {} ja copiada", id, ver);
                }
                any = true;
            }
            None => {
                if dest.join("manifest.json").is_file() { any = true; logf!("extensao {}: usando copia antiga", id); }
                else { logf!("extensao {}: nao encontrada no Brave/Chrome/Edge", id); }
            }
        }
    }
    if any { Some(dest_root) } else { None }
}

/// Consulta a última Release no GitHub. Devolve (tag, link) se for mais nova que esta versão.
fn check_update(repo: &str) -> Option<(String, String)> {
    use std::io::{Read, Write};
    let host = "api.github.com";
    let addr = std::net::ToSocketAddrs::to_socket_addrs(&(host, 443)).ok()?.next()?;
    let tcp = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(8)).ok()?;
    let _ = tcp.set_read_timeout(Some(std::time::Duration::from_secs(8)));
    let mut s = native_tls::TlsConnector::new().ok()?.connect(host, tcp).ok()?;
    let req = format!("GET /repos/{repo}/releases/latest HTTP/1.0\r\nHost: {host}\r\nUser-Agent: PokeIdleHub/{VERSAO}\r\nAccept: application/vnd.github+json\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).ok()?;
    let mut buf = Vec::new();
    let _ = s.take(512 * 1024).read_to_end(&mut buf);
    let txt = String::from_utf8_lossy(&buf);
    if !txt.starts_with("HTTP/1.1 200") && !txt.starts_with("HTTP/1.0 200") { logf!("atualizacao: sem release ({})", txt.lines().next().unwrap_or("")); return None; }
    let v: serde_json::Value = serde_json::from_str(txt.split("\r\n\r\n").nth(1)?.trim()).ok()?;
    let tag = v.get("tag_name")?.as_str()?.to_string();
    let url = v.get("html_url").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let url = if url.starts_with("https://github.com/") { url } else { format!("https://github.com/{repo}/releases/latest") };
    logf!("atualizacao: ultima {} (esta {})", tag, VERSAO);
    if ver_num(&tag) > ver_num(VERSAO) { Some((tag, url)) } else { None }
}

fn save_config(c: &Config) {
    let _ = std::fs::write(base_dir().join("config.json"), serde_json::to_string_pretty(c).unwrap());
}

fn load_config() -> Config {
    let p = base_dir().join("config.json");
    match std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str::<Config>(&s).ok()) {
        Some(mut c) => {
            // canais novos que vierem no app entram mesmo com config antigo
            for d in canais_padrao() { if !c.canais.iter().any(|x| x.eq_ignore_ascii_case(&d)) { c.canais.push(d); } }
            for d in extensoes_padrao() { if !c.extensoes.iter().any(|x| x == &d) { c.extensoes.push(d); } }
            for d in kick_canais_padrao() { if !c.kick_canais.iter().any(|x| x.eq_ignore_ascii_case(&d)) { c.kick_canais.push(d); } }
            c.canais.retain(|x| !CANAIS_REMOVIDOS.contains(&x.trim().to_lowercase().as_str()));
            c.kick_canais.retain(|x| !CANAIS_REMOVIDOS.contains(&x.trim().to_lowercase().as_str()));
            if c.repo_github == "sourafaelads/pokeidle-hub" { c.repo_github = repo_padrao(); } // nome antigo
            c.contas.truncate(4); // máximo de 4 contas (regras do jogo)
            if c.contas.is_empty() { c.contas = Config::default().contas; }
            c
        }
        None => {
            let c = Config::default();
            let _ = std::fs::write(&p, serde_json::to_string_pretty(&c).unwrap());
            c
        }
    }
}

// ---------- medidor de RAM (log + memoria.csv + barra) ----------
fn mb(b: u64) -> u64 { (b + 512 * 1024) / (1024 * 1024) }

/// Pede ao motor a lista de processos; a resposta volta como Msg::Mem.
fn pedir_memoria(wv: &WebView, proxy: &tao::event_loop::EventLoopProxy<Msg>) {
    let p = proxy.clone();
    if let Err(e) = wv.process_report(Box::new(move |v| { let _ = p.send_event(Msg::Mem(v)); })) {
        logf!("medidor: motor não informou os processos ({:?})", e);
    }
}

fn host_de(url: &str) -> String {
    let u = url.split("://").nth(1).unwrap_or(url);
    let h = u.split(['/', '?', '#']).next().unwrap_or("");
    if url.starts_with("chrome-extension://") { "extensão".into() } else if h.is_empty() { "?".into() } else { h.to_string() }
}

/// Monta o relatório: (texto do log, começo da linha do CSV, total em bytes, resumo para a barra)
fn relatorio_memoria(procs: &[wry::ProcMem], donos: &std::collections::HashMap<u32, String>, n_contas: usize) -> (String, String, u64, String) {
    use std::collections::BTreeMap;
    let app = wry::process_memory(std::process::id()).0;
    let mut cat: BTreeMap<String, u64> = BTreeMap::new();
    let mut linhas = Vec::new();
    let mut total = app;
    for p in procs {
        total += p.private_ws;
        let mut quem: Vec<String> = Vec::new();
        for (raiz, url) in &p.frames {
            let q = donos.get(raiz).cloned().unwrap_or_else(|| host_de(url));
            if !quem.contains(&q) { quem.push(q); }
        }
        let grupo = match p.kind.as_str() {
            "renderer" if quem.is_empty() => "extensões/workers".to_string(),
            "renderer" => {
                let q = &quem[0];
                if q.starts_with("conta") { q.split_whitespace().next().unwrap_or(q).to_string() }
                else if q.starts_with("live ") { "lives".into() }
                else if q == "barra" || q == "grade" || q.starts_with("painel") || q.starts_with("login") { "interface".into() }
                else if q == "rotom" || q == "extensão" { "extensões/workers".into() }
                else { "outros".into() }
            }
            _ => "motor".to_string(),
        };
        *cat.entry(grupo).or_default() += p.private_ws;
        linhas.push((p.private_ws, format!("  {:>5} MB  {:<9} pid {:<6} {}", mb(p.private_ws), p.kind, p.pid, quem.join(", "))));
    }
    linhas.sort_by(|a, b| b.0.cmp(&a.0));
    let min = T0.get().map(|t| t.elapsed().as_secs() / 60).unwrap_or(0);
    let g = |k: &str| mb(*cat.get(k).unwrap_or(&0));
    let mut txt = format!("medidor: RAM total {} MB ({} processos + app {} MB) aos {} min\n", mb(total), procs.len(), mb(app), min);
    for (k, v) in &cat { txt.push_str(&format!("  [{}] {} MB\n", k, mb(*v))); }
    for (_, l) in &linhas { txt.push_str(l); txt.push('\n'); }
    let contas: Vec<String> = (1..=4).map(|i| if i <= n_contas { g(&format!("conta{}", i)).to_string() } else { String::new() }).collect();
    let csv = format!("{},{},{},{},{},{},{},{},{},{}",
        min, mb(total), mb(app), g("motor"), contas.join(","), g("lives"), g("extensões/workers"), g("interface"), g("outros"), procs.len());
    let mut tip = format!("RAM total: {} MB", mb(total));
    for i in 1..=n_contas { tip.push_str(&format!("\nConta {}: {} MB", i, g(&format!("conta{}", i)))); }
    tip.push_str(&format!("\nLives: {} MB\nMotor do Edge: {} MB\nExtensões: {} MB", g("lives"), g("motor"), g("extensões/workers")));
    tip.push_str(&format!("\nBarra e painéis: {} MB\nApp: {} MB", g("interface"), mb(app)));
    if g("outros") > 0 { tip.push_str(&format!("\nOutros: {} MB", g("outros"))); }
    tip.push_str("\n\nClique: gerenciador do motor. Histórico em memoria.csv");
    (txt, csv, total, tip)
}

#[derive(Debug)]
enum Msg {
    Tab(usize),
    Grid,
    Reload(Option<usize>), // None = todas
    OpenConfig,
    DevTools,
    OpenDevTools,
    DiscordMode,
    TaskMgr,
    Rotom,
    Insta,
    UpdateAvail(String, String),
    OpenUpdate,
    Nick(usize, String),
    Stats(usize, String),
    Drop(usize),
    Top(usize),
    Kick(usize, bool),
    TwLogin(usize),
    KickLogin(usize),
    LiveShow(usize),
    LiveStatus(usize, String, serde_json::Value),
    SetLives(Vec<String>),
    Acao(usize, String),
    ReportPanel,
    ReportSend(String),
    ReportDone(bool, String),
    GradeOculta(Vec<String>),
    AcaoRes(usize, serde_json::Value),
    LivesPanel,
    TwLive(Vec<String>),
    TwCancel,
    TwStatus(usize, String),
    Tick,
    Mem(Vec<wry::ProcMem>),
    Rename(usize, String),
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (b.get(i + 1).and_then(|c| (*c as char).to_digit(16)), b.get(i + 2).and_then(|c| (*c as char).to_digit(16))) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_msg(s: &str) -> Option<Msg> {
    let s = s.trim();
    if s == "grid" { return Some(Msg::Grid); }
    if s == "config" { return Some(Msg::OpenConfig); }
    if s == "devtools" { return Some(Msg::DevTools); }
    if s == "opendevtools" { return Some(Msg::OpenDevTools); }
    if s == "dmode" { return Some(Msg::DiscordMode); }
    if s == "taskmgr" { return Some(Msg::TaskMgr); }
    if s == "rotom" { return Some(Msg::Rotom); }
    if s == "insta" { return Some(Msg::Insta); }
    if s == "livespanel" { return Some(Msg::LivesPanel); }
    if s == "report" { return Some(Msg::ReportPanel); }
    if let Some(j) = s.strip_prefix("reportsend:") { return serde_json::from_str::<String>(j).ok().map(Msg::ReportSend); }
    if let Some(j) = s.strip_prefix("gradeoculta:") { return serde_json::from_str::<Vec<String>>(j).ok().map(Msg::GradeOculta); }
    if let Some(r) = s.strip_prefix("acao:") {
        let (i, a) = r.split_once(':')?;
        if a == "reset" || a == "vender" { return i.parse().ok().map(|i| Msg::Acao(i, a.to_string())); }
        return None;
    }
    if let Some(j) = s.strip_prefix("lives:") { return serde_json::from_str::<Vec<String>>(j).ok().map(Msg::SetLives); }
    if let Some(n) = s.strip_prefix("liveshow:") { return n.parse().ok().map(Msg::LiveShow); }
    if s == "update" { return Some(Msg::OpenUpdate); }
    if s == "reload:all" { return Some(Msg::Reload(None)); }
    if let Some(n) = s.strip_prefix("tab:") { return n.parse().ok().map(Msg::Tab); }
    if let Some(n) = s.strip_prefix("drop:") { return n.parse().ok().map(Msg::Drop); }
    if let Some(n) = s.strip_prefix("top:") { return n.parse().ok().map(Msg::Top); }
    if let Some(r) = s.strip_prefix("kick:") {
        let (i, on) = r.split_once(':')?;
        return i.parse().ok().map(|i| Msg::Kick(i, on == "1"));
    }
    if let Some(n) = s.strip_prefix("twlogin:") { return n.parse().ok().map(Msg::TwLogin); }
    if s == "twcancel" { return Some(Msg::TwCancel); }
    if let Some(n) = s.strip_prefix("kicklogin:") { return n.parse().ok().map(Msg::KickLogin); }
    if let Some(n) = s.strip_prefix("kickshow:") { return n.parse().ok().map(Msg::LiveShow); }
    if let Some(n) = s.strip_prefix("reload:") { return n.parse().ok().map(|i| Msg::Reload(Some(i))); }
    if let Some(r) = s.strip_prefix("rename:") {
        let (i, name) = r.split_once(':')?;
        let name: String = pct_decode(name).trim().chars().take(24).collect();
        return i.parse().ok().map(|i| Msg::Rename(i, name));
    }
    None
}

// Script injetado SÓ na página principal de cada conta: apenas atalhos de teclado.
// (Nada de mexer em visibilidade/foco: isso quebra a verificação da Cloudflare.
//  O "nunca congelar" fica a cargo das flags do motor.)
const GAME_SCRIPT: &str = r#"(function(){
  if (window !== window.top || window.__hub) return; window.__hub = true;
  window.addEventListener('keydown', e => {
    if (!window.ipc) return;
    if (e.ctrlKey && e.key >= '1' && e.key <= '9') { window.ipc.postMessage('tab:' + (+e.key - 1)); e.preventDefault(); }
    else if (e.ctrlKey && (e.key === 'g' || e.key === 'G')) { window.ipc.postMessage('grid'); e.preventDefault(); }
    else if (e.ctrlKey && (e.key === 'p' || e.key === 'P')) { window.ipc.postMessage('rotom'); e.preventDefault(); e.stopPropagation(); }
    else if (e.key === 'F12') { window.ipc.postMessage('opendevtools'); e.preventDefault(); }
  }, true);

  // --- Nick da conta: o "Nv NN" mais alto da coluna da esquerda é o do jogador;
  //     o nick é o texto na mesma linha, à esquerda dele.
  function leafText(x){ return (x.children.length ? '' : (x.textContent || '').trim()); }
  const NV = /^Nv\.?\s*\d+$/i;
  // "Nv NN" da coluna da esquerda, de cima para baixo: [0] = jogador, [1] = Pokémon em campo
  function leftNvs(){
    const vw = innerWidth, out = [];
    for (const e of document.querySelectorAll('body *')) {
      if (e.children.length > 3) continue;
      const t = (e.textContent || '').trim();
      if (!NV.test(t)) continue;
      if ([...e.children].some(c => NV.test((c.textContent || '').trim()))) continue;
      const r = e.getBoundingClientRect();
      if (r.width && r.left < vw * 0.22) out.push([r, e, t]);
    }
    return out.sort((a, b) => a[0].top - b[0].top);
  }
  // texto na mesma linha, à esquerda do elemento
  function ownText(x){ let t = ''; for (const n of x.childNodes) if (n.nodeType === 3) t += n.textContent; return t.trim(); }
  function okLabel(t){ return t.length >= 2 && t.length <= 24 && !/^Nv/i.test(t) && !/\d[.,]\d/.test(t) && !t.includes('/'); }
  function rowLabel(r, e){
    for (let p = e.parentElement, k = 0; p && k < 2; p = p.parentElement, k++) {
      const t = ownText(p); if (t && okLabel(t)) return t;
    }
    let p = e; for (let k = 0; k < 4 && p.parentElement; k++) p = p.parentElement;
    const cy = r.top + r.height / 2;
    let best = null, bestRight = -1e9;
    for (const x of p.querySelectorAll('*')) {
      if (x === e || e.contains(x)) continue;
      const t = leafText(x) || ownText(x);
      if (!okLabel(t)) continue;
      const q = x.getBoundingClientRect();
      if (!q.width || Math.abs(q.top + q.height / 2 - cy) > Math.max(r.height, 14)) continue;
      if (q.right > r.left + 4) continue;
      if (q.right > bestRight) { bestRight = q.right; best = t; }
    }
    return best;
  }
  function findNick(){
    try {
      const e = document.getElementById('tr-nick');
      const t = e ? (e.textContent || '').trim() : '';
      if (t && /[A-Za-z0-9]/.test(t)) return t;
      if (e) return null; // o jogo ainda está carregando o nick ("—")
      const n = leftNvs()[0]; return n ? rowLabel(n[0], n[1]) : null;
    } catch (_) { return null; }
  }
  // Barras da coluna da esquerda: XP do jogador, HP e XP do Pokémon em campo
  function leftBars(){
    const vw = innerWidth, xp = [], hp = [];
    for (const e of document.querySelectorAll('body *')) {
      const t = leafText(e);
      if (!t) continue;
      const r = e.getBoundingClientRect();
      if (!r.width || r.left > vw * 0.22) continue;
      if (/^[\d.,]+\s*\/\s*[\d.,]+\s*xp$/i.test(t)) xp.push([r.top, t.replace(/\s*xp$/i, '')]);
      else if (/^[\d.,]+\s*\/\s*[\d.,]+$/.test(t)) hp.push([r.top, t]);
    }
    xp.sort((a, b) => a[0] - b[0]); hp.sort((a, b) => a[0] - b[0]);
    return { xp, hp };
  }
  // Bônus da coluna da esquerda: linhas com "+NN% XP" (VIP, Guild, Twitch...)
  const PCT = /\+\s*\d+(?:[.,]\d+)?\s*%/;
  function leftBonus(){
    const vw = innerWidth, cand = [];
    for (const e of document.querySelectorAll('body *')) {
      const raw = e.textContent || '';
      if (raw.length > 120 || !PCT.test(raw)) continue; // filtro barato antes do innerText
      const r = e.getBoundingClientRect();
      if (!r.width || r.right > vw * 0.2 || r.height > 60) continue;
      const t = (e.innerText || '').replace(/\s+/g, ' ').trim();
      if (!t || t.length > 60 || !PCT.test(t)) continue;
      cand.push({ e, r, t });
    }
    // fica só com o elemento mais externo de cada linha (o "VIP +50% XP 30 dias", não o "+50% XP" de dentro)
    const keep = cand.filter(c => !cand.some(o => o !== c && o.e.contains(c.e)));
    const seen = {}, out = [];
    keep.sort((x, y) => x.r.top - y.r.top).forEach(c => { if (!seen[c.t]) { seen[c.t] = 1; out.push(c.t); } });
    return out.slice(0, 6);
  }
  function collectLeft(){
    const o = {};
    try { o.bon = leftBonus(); } catch (_) {}
    // cartão "Em campo" do jogo: #ativo-card (.ativo-nome, .pl-lv, .pk-selo-n, .barra.hp/.barra.xp)
    try {
      const ac = document.getElementById('ativo-card');
      const nomeEl = ac && ac.querySelector('.ativo-nome');
      if (nomeEl) {
        const lv = nomeEl.querySelector('.pl-lv');
        const sp = s => { const e = ac.querySelector(s); return e ? (e.textContent || '').trim() : ''; };
        o.pk = {
          name: ownText(nomeEl) || (nomeEl.textContent || '').replace(lv ? lv.textContent : '', '').trim(),
          lvl: ((lv && lv.textContent) || '').replace(/\D+/g, ''),
          n: sp('.pk-selo-n').replace(/^N\s*/i, ''),
          hp: sp('.barra.hp span'),
          xp: sp('.barra.xp span').replace(/\s*xp$/i, ''),
          img: '',
        };
      }
    } catch (_) {}
    try {
      const nv = leftNvs(), bars = leftBars();
      const num = t => (/(\d+)/.exec(t) || [])[1] || '';
      if (nv[0]) o.pl = { lvl: num(nv[0][2]), xp: bars.xp[0] ? bars.xp[0][1] : '' };
      if (nv[1] && !o.pk) {
        const top = nv[1][0].top;
        const hp = bars.hp.find(h => h[0] > top - 5);
        const xp = bars.xp.find(x => x[0] > top - 5 && (!bars.xp[0] || x !== bars.xp[0]));
        o.pk = { name: rowLabel(nv[1][0], nv[1][1]) || 'Pokémon', lvl: num(nv[1][2]), hp: hp ? hp[1] : '', xp: xp ? xp[1] : '', img: '' };
        // sprite = a MAIOR imagem do cartão "Em campo" (ícones de item/tipo são pequenos)
        { const r0 = nv[1][0]; let box = nv[1][1], best = null, area = 0;
          for (let k = 0; k < 5 && box.parentElement; k++) box = box.parentElement;
          for (const im of box.querySelectorAll('img')) {
            if (!/^https:/.test(im.src)) continue;
            const q = im.getBoundingClientRect(), a = q.width * q.height;
            if (q.width < 28 || Math.abs((q.top + q.height / 2) - (r0.top + r0.height / 2)) > 120) continue;
            if (a > area) { area = a; best = im; }
          }
          if (best) o.pk.img = best.src; }
      }
    } catch (_) {}
    return o;
  }
  // o nick só é lido até ser encontrado (2 leituras iguais seguidas); depois fica fixo até a página recarregar
  let lastNick = null, cand = null;
  function nickLoop(){
    if (!lastNick) {
      const n = kicked() ? null : findNick(); // com o aviso de "outro lugar" na tela, não confia na leitura
      if (n && n === cand && window.ipc) { lastNick = n; window.ipc.postMessage('nick:' + n); }
      cand = n;
      setTimeout(nickLoop, 4000);
    }
  }
  setTimeout(nickLoop, 3000); // assíncrono: as funções/constantes abaixo já existem quando rodar

  // --- Estatísticas do painel "Modo Economia" (para o painel de grade do app)
  function findPanel(){
    let h = null;
    for (const e of document.querySelectorAll('body *')) { if (/^modo economia$/i.test(leafText(e))) { h = e; break; } }
    if (!h) return null;
    const top = h.getBoundingClientRect().top;
    let best = h, p = h.parentElement;
    while (p && p !== document.body) {
      const r = p.getBoundingClientRect();
      if (r.width > innerWidth * 0.8 || r.top < top - 40) break;
      best = p; p = p.parentElement;
    }
    return best;
  }
  const LABELS = ['XP TREINADOR', 'XP POKÉMON', 'XP POKEMON', 'LUCRO LÍQUIDO', 'LUCRO LIQUIDO', 'ABATES', 'CAPTURAS'];
  const NUM = /^[−\-+]?[\d.,]+[kKmM]?$/;
  // aviso de "conta logada em outro dispositivo/aba"
  const KICK = /(logad[ao]|conectad[ao]|abert[ao]|aces?sad[ao]|entrou|sess[aã]o)\b[^.\n]{0,40}\b(em\s+)?outr[oa]\s+(dispositivo|aparelho|lugar|aba|navegador|janela|computador|local)|another (device|tab|location)/i;
  // só conta se a tela de aviso estiver VISÍVEL (o jogo deixa ela escondida na página o tempo todo)
  function shown(e){
    if (!e.getClientRects().length) return false;
    for (let x = e; x && x !== document.documentElement; x = x.parentElement) {
      const cs = getComputedStyle(x);
      if (cs.display === 'none' || cs.visibility === 'hidden' || parseFloat(cs.opacity) === 0) return false;
    }
    const r = e.getBoundingClientRect();
    return r.width > 20 && r.height > 20;
  }
  function kicked(){
    try {
      for (const e of document.querySelectorAll('body *')) {
        if (e.children.length > 2) continue;
        const t = e.textContent || '';
        if (t.length > 300 || !KICK.test(t)) continue;
        if (shown(e)) return t.replace(/\s+/g, ' ').trim().slice(0, 120);
      }
    } catch (_) {}
    return '';
  }
  // ---------- leitura pelos identificadores do próprio jogo (não depende da conta estar visível) ----------
  const Q = (sel, root) => (root || document).querySelector(sel);
  const QA = (sel, root) => [...(root || document).querySelectorAll(sel)];
  const TX = e => e ? (e.textContent || '').replace(/\s+/g, ' ').trim() : '';
  const ABS = u => { try { return u ? new URL(u, location.href).href : ''; } catch (_) { return ''; } };
  function collectIds(){
    if (!Q('#eco-placar')) return null;
    const out = { ok: true, src: 'ids' };
    out.kick = kicked();
    // treinador
    const lvl = TX(Q('#tr-level')), xpt = TX(Q('#tr-xp-txt')).replace(/\s*xp$/i, '');
    if (lvl || xpt) out.pl = { lvl: lvl.replace(/\D+/g, ''), xp: xpt };
    // Pokémon em campo
    const ac = Q('#ativo-card'), nomeEl = ac && Q('.ativo-nome', ac);
    if (nomeEl) {
      const lv = Q('.pl-lv', nomeEl);
      out.pk = { name: ownText(nomeEl) || TX(nomeEl).replace(TX(lv), '').trim(), lvl: TX(lv).replace(/\D+/g, ''),
                 n: TX(Q('.pk-selo-n', ac)).replace(/^N\s*/i, ''), hp: TX(Q('.barra.hp span', ac)), xp: TX(Q('.barra.xp span', ac)).replace(/\s*xp$/i, ''), img: '' };
    }
    // bônus ativos (lado esquerdo)
    out.bon = QA('#tr-ativos .tr-ativo').map(e => {
      const t = [...e.children].map(TX).filter(Boolean).join(' ') || TX(e);
      return (/conectar|vincular/i.test(e.className) && !/conectar|vincular/i.test(t) ? 'Conectar ' : '') + t;
    }).filter(Boolean).slice(0, 6);
    // sessão
    out.hunt = TX(Q('#eco-onde')) || TX(Q('#hud-hunt'));
    out.timer = TX(Q('.eco-tempo'));
    out.estado = TX(Q('.eco-estado'));
    const bt = TX(Q('.bxp-total b')); if (bt) out.bonus = bt;
    out.stats = QA('.eco-kpi').map(k => ({ l: TX(Q('.eco-kpi-rot', k)), v: TX(Q('.eco-kpi-v', k)), r: TX(Q('.eco-kpi-h', k)), s: TX(Q('.eco-kpi-sub', k)) })).filter(x => x.l && x.v);
    out.depotN = TX(Q('[data-eco-n="depot"]'));
    // achados: só os slots visíveis e com número
    out.found = [];
    out.foundIn = TX(Q('.eco-achados-lugar')).replace(/^[·\s]+/, '');
    for (const sl of QA('.eco-slot')) {
      if (sl.hidden || sl.hasAttribute('hidden')) continue;
      const c = TX(Q('b', sl));
      if (!c || c === '0') continue;
      const im = Q('img', sl);
      out.found.push({ c, n: sl.getAttribute('title') || '', campo: sl.getAttribute('data-campo') || '', img: im ? ABS(im.getAttribute('src')) : '', shiny: /shiny/.test(sl.className) });
    }
    // itens raros (aba) e o "+N" da sessão
    const rr = Q('.eco-cat[data-eco-cat="raros"]');
    if (rr) out.rare = { t: TX(Q('em', rr)), p: TX(Q('.eco-cat-mais', rr)).replace(/\D+/g, '') };
    // itens da bolsa (aba aberta: pokébolas, poções...)
    out.items = QA('.eco-grade-itens .eco-item').slice(0, 8).map(it => { const im = Q('img', it); return { c: TX(Q('.eco-item-q', it)).replace(/^[×x]\s*/, ''), n: it.getAttribute('title') || '', img: im ? ABS(im.getAttribute('src')) : '' }; }).filter(x => x.c);
    // gastos da sessão
    out.spent = QA('.eco-gasto').map(g => ({ c: TX(Q('b', g)), n: (g.getAttribute('title') || '').split(':')[0] }));
    // melhor captura = a linha marcada como recorde (maior Nota); "última melhor" = o recorde anterior a ela
    const NOTA = t => parseFloat(String(t || '').replace(/\./g, '').replace(',', '.')) || 0;
    const capRow = r => { const hr = Q('.cap-hora', r); return { k: r.getAttribute('data-k') || '', rec: r.classList.contains('recorde'),
      name: TX(Q('.cap-nome', r)), nv: TX(Q('.cap-nv', r)).replace(/\D+/g, ''), n: TX(Q('.pk-selo-n', r)).replace(/^N\s*/i, ''),
      iv: TX(Q('.pk-selo-iv', r)).replace(/^IV\s*/i, ''), q: TX(Q('.pk-selo-q', r)).replace(/^Q\s*/i, ''), p: TX(Q('.cm-pot', r)),
      h: hr ? (hr.getAttribute('title') || TX(hr)) : '', img: '' }; };
    const caps = QA('.capturas-linha').map(capRow);
    const rec = caps.find(r => r.rec) || caps[0];
    if (rec) {
      out.best = rec;
      const t0 = parseInt(rec.k, 10) || 0;
      const antes = caps.filter(r => r !== rec && t0 && (parseInt(r.k, 10) || 0) < t0).sort((a, b) => NOTA(b.n) - NOTA(a.n));
      if (antes[0]) out.prev = antes[0];
      const CC = window.__hubCalc || {};
      for (const x of [out.best, out.prev]) { if (!x) continue; const c = CC[x.k]; if (c) { x.fin = c.fin; x.ivs = c.ivs; } else if (x === out.best) x.pend = 1; }
    }
    // o que o automático está usando (pokébola e poção) — para o aviso de estoque baixo
    const NUM = t => parseInt(String(t || '').replace(/\D+/g, ''), 10) || 0;
    const chk = id => { const e = Q('#' + id); return !!(e && e.checked); };
    const chipsOn = id => QA('#' + id + ' .auto-chip.on').map(b => ({ n: (b.getAttribute('title') || '').split(/\s[—–-]\s/)[0].trim(), q: NUM(TX(Q('.q', b))) }));
    if (Q('#auto-ball-opts') || Q('#auto-potion-opts')) out.uso = {
      ball: (chk('auto-ball-captura') || chk('auto-ball-sem-parar')) ? chipsOn('auto-ball-opts') : [],
      pot: chk('auto-potion') ? chipsOn('auto-potion-opts') : [] };
    return out;
  }
  function collect(){
    try { const o = collectIds(); if (o) return o; } catch (_) {}
    return collectOld();
  }
  function collectOld(){
    const out = { ok: false };
    out.kick = kicked();
    try {
      const P = findPanel();
      Object.assign(out, collectLeft());
      if (!P) { out.logged = !!document.querySelector('[class*="inventario" i], [class*="inventory" i]') || /abrir invent/i.test(document.body.innerText.slice(0, 4000)); return out; }
      out.ok = true;
      const txt = P.innerText || '';
      const lines = txt.split('\n').map(x => x.trim()).filter(Boolean);
      const hunt = lines.find(l => /n[ií]vel\s*\d+/i.test(l) && l.length < 60);
      if (hunt) out.hunt = hunt;
      const tm = /(\d+:\d{2}(?::\d{2})?)\s*ca[cç]ando/i.exec(txt); if (tm) out.timer = tm[1];
      const xp = /XP\s*\+?\s*([\d.,]+\s*%)/i.exec(txt); if (xp) out.bonus = '+' + xp[1].replace(/\s/g, '');
      out.stats = [];
      const seen = {};
      for (let k = 0; k < lines.length; k++) {
        const L = lines[k].toUpperCase();
        if (!LABELS.includes(L) || seen[L]) continue;
        const v = lines[k + 1] || '', r = lines[k + 2] || '', sub = lines[k + 3] || '';
        if (!NUM.test(v.replace(/\s/g, ''))) continue;
        seen[L] = 1;
        out.stats.push({ l: lines[k], v, r: /\/h$/.test(r) ? r : '', s: (sub && !LABELS.includes(sub.toUpperCase()) && !/^(achados|gastos|capturas|itens)\b/i.test(sub)) ? sub : '' });
      }
      // Achados (drops raros da sessão)
      out.found = [];
      try {
        let hd = null;
        for (const e of P.querySelectorAll('*')) { if (/^achados\b/i.test(leafText(e) || ownText(e))) { hd = e; break; } }
        if (hd) {
          out.foundIn = leafText(hd).replace(/^achados\s*[·•\-]?\s*/i, '');
          // área dos achados: abaixo do título, à esquerda do título "GASTOS"
          const hr = hd.getBoundingClientRect();
          let xmax = hr.left + 320;
          for (const e of P.querySelectorAll('*')) { if (/^gastos\b/i.test(leafText(e) || ownText(e))) { const g = e.getBoundingClientRect(); if (g.left > hr.left) xmax = g.left - 4; break; } }
          for (const img of P.querySelectorAll('img')) {
            const q = img.getBoundingClientRect();
            if (!q.width || q.left < hr.left - 8 || q.right > xmax || q.top < hr.bottom - 2 || q.top > hr.bottom + 140) continue;
            let tile = img.parentElement, cnt = '';
            for (let k = 0; k < 3 && tile; k++, tile = tile.parentElement) {
              const m = /(\d+)\s*$/.exec((tile.innerText || '').trim()); if (m) { cnt = m[1]; break; }
            }
            const src = /^(https?:|data:image\/)/.test(img.src) ? img.src : '';
            out.found.push({ img: src, n: img.alt || img.title || '', c: cnt || '1' });
            if (out.found.length >= 8) break;
          }
        }
      } catch (_) {}
      // "Itens Raros N" (+M desde que ligou)
      try {
        for (const e of document.querySelectorAll('body *')) {
          if (!/^itens raros$/i.test(leafText(e))) continue;
          let p = e.parentElement; let t = '';
          for (let k = 0; k < 3 && p; k++, p = p.parentElement) { t = (p.innerText || '').replace(/\s+/g, ' '); if (/\d/.test(t)) break; }
          const total = /itens raros\s*(\d+)/i.exec(t), plus = /\+\s*(\d+)/.exec(t);
          out.rare = { t: total ? total[1] : '', p: plus ? plus[1] : '' };
          break;
        }
      } catch (_) {}
      // Melhor captura da sessão (maior Nota "N x,xxx" da lista de capturas)
      try {
        const nval = t => parseFloat(String(t).replace(/^N\s*/i, '').replace(/\./g, '').replace(',', '.')) || 0;
        let best = null;
        for (const e of P.querySelectorAll('*')) {
          const t = leafText(e);
          if (!/^N\s*[\d.,]+$/.test(t)) continue;
          // sobe até o "cartão" da captura (que tem nome + Nv + IV)
          let card = e.parentElement;
          for (let k = 0; k < 5 && card; k++, card = card.parentElement) {
            const it = card.innerText || '';
            if (/Nv\s*\d+/.test(it) && /IV\s*\d+/.test(it)) break;
          }
          if (!card) continue;
          const lines = (card.innerText || '').split('\n').map(x => x.trim()).filter(Boolean);
          const g = re => { const l = lines.find(x => re.test(x)); return l ? l : ''; };
          const name = lines.find(x => /^[A-Za-zÀ-ÿ][A-Za-zÀ-ÿ .'\-]{1,30}$/.test(x) && !/^(Nv|IV|Q|N|P\d)\b/.test(x)) || '';
          const nv = (/Nv\s*(\d+)/.exec(card.innerText) || [])[1] || '';
          const cap = { name, nv, n: t.replace(/^N\s*/i, ''), iv: g(/^IV\s*\d+/).replace(/^IV\s*/, ''), q: g(/^Q\s*[\d.,]+/).replace(/^Q\s*/, ''),
                        p: g(/^P\d+$/), img: '' };
          const im = card.querySelector('img'); if (im && /^(https?:|data:image\/)/.test(im.src)) cap.img = im.src;
          cap.v = nval(t);
          if (!best || cap.v > best.v) best = cap;
        }
        if (best) { delete best.v; out.best = best; }
      } catch (_) {}
      out.items = [];
      for (const e of P.querySelectorAll('*')) {
        const t = leafText(e);
        if (!/^[×x]\s*[\d.,]+$/.test(t)) continue;
        let p = e.parentElement, img = null;
        for (let k = 0; k < 3 && p && !img; k++, p = p.parentElement) img = p.querySelector('img');
        let src = img ? img.src : '';
        if (!/^(https?:|data:image\/)/.test(src)) src = '';
        out.items.push({ c: t.replace(/^[×x]\s*/, ''), img: src, n: img ? (img.alt || img.title || '') : '' });
        if (out.items.length >= 8) break;
      }
    } catch (e) { out.err = String(e).slice(0, 80); }
    return out;
  }
  window.__hubDump = function(){ if (window.ipc) window.ipc.postMessage('dump:' + document.documentElement.outerHTML); };
  let lastStats = '', watch = false, timer = null;
  // --- Nota na evolução final + IV de cada stat do recorde novo.
  //     Abre a ficha e a calculadora do jogo, lê e fecha — só com a conta fora da vista e sem nenhuma janela do jogo aberta.
  window.__hubCalc = (function(){ try { return JSON.parse(localStorage.getItem('__hubCalc2') || '{}') || {}; } catch (_) { return {}; } })();
  function saveCalc(){ try { const ks = Object.keys(window.__hubCalc); while (ks.length > 60) delete window.__hubCalc[ks.shift()]; localStorage.setItem('__hubCalc2', JSON.stringify(window.__hubCalc)); } catch (_) {} }
  const T = e => e ? (e.textContent || '').replace(/\s+/g, ' ').trim() : '';
  const sleep = ms => new Promise(r => setTimeout(r, ms));
  async function until(fn, ms){ const t0 = Date.now(); while (Date.now() - t0 < ms) { const v = fn(); if (v) return v; await sleep(150); } return null; }
  const aberto = id => { const m = document.getElementById(id); return m && !m.classList.contains('hidden') ? m : null; };
  let probing = false; const falhas = {};
  async function probe(){
    if (probing) return;
    if (document.visibilityState !== 'hidden' && document.hasFocus()) return; // alguém está olhando esta conta
    const row = document.querySelector('.capturas-linha.recorde'); if (!row) return;
    const k = row.getAttribute('data-k'); if (!k || window.__hubCalc[k] || (falhas[k] || 0) >= 3) return;
    if ([...document.querySelectorAll('.modal[id]')].some(m => !m.classList.contains('hidden'))) return; // não atrapalha o que estiver aberto
    probing = true;
    try {
      row.click();
      if (!await until(() => aberto('ficha') && document.getElementById('fi-calc'), 5000)) throw 0;
      const ivs = [...document.querySelectorAll('#ficha-corpo .fi-stats:not(.fi-stats-refino) .fi-stat')]
        .map(x => ({ s: T(x.querySelector('.fi-stat-nome')), v: parseInt(T(x.querySelector('.fi-iv')).replace(/\D+/g, ''), 10) || 0 })).filter(x => x.s && x.v);
      // tem evolução? (a ficha mostra a cadeia com os próximos estágios)
      const temEvo = !!document.querySelector('#ficha-corpo .fi-cadeia-destinos .fi-cadeia-no');
      document.getElementById('fi-calc').click();
      if (!await until(() => aberto('calc') && document.getElementById('calc-valor'), 5000)) throw 0;
      // espera os cartões da última etapa aparecerem (a calculadora carrega a espécie final depois)
      if (temEvo) await until(() => document.querySelector('#calc-potencial .calc-pot-card .calc-pot-card-nota b'), 6000);
      await sleep(400);
      const fin = [...document.querySelectorAll('#calc-potencial .calc-pot-card, #calc-potencial-mega:not(.hidden) .calc-pot-card')]
        .map(c => ({ nome: T(c.querySelector('.calc-pot-card-nome')), n: T(c.querySelector('.calc-pot-card-nota b')), mega: !!c.closest('#calc-potencial-mega') })).filter(x => x.nome && x.n);
      if (temEvo && !fin.length) throw 0; // ainda não carregou: tenta de novo depois
      window.__hubCalc[k] = { fin, ivs }; saveCalc();
    } catch (_) { falhas[k] = (falhas[k] || 0) + 1; }
    if (aberto('calc')) { const b = document.getElementById('calc-fechar'); if (b) b.click(); await sleep(250); }
    if (aberto('ficha')) { const b = document.getElementById('ficha-fechar'); if (b) b.click(); }
    probing = false;
  }
  setInterval(() => { probe().catch(() => { probing = false; }); }, 8000);

  function statsTick(){
    if (window.ipc) {
      const j = JSON.stringify(collect());
      if (j !== lastStats) { lastStats = j; window.ipc.postMessage('stats:' + j); }
    }
    timer = setTimeout(statsTick, watch ? 2000 : 20000); // grade aberta: 3 s; fechada: 20 s (só p/ alerta de drop)
  }
  window.__hubWatch = function(on){
    on = !!on; if (on === watch) return; watch = on;
    clearTimeout(timer); timer = setTimeout(statsTick, on ? 50 : 20000);
  };
  timer = setTimeout(statsTick, 3000);

  // Ações pedidas pelo cartão da grade: zerar a sessão e vender todo o Depot (com a confirmação do próprio jogo)
  window.__hubAcao = async function(a){
    const res = (ok, msg) => { try { window.ipc.postMessage('acaores:' + JSON.stringify({ a, ok, msg })); } catch (_) {} };
    const sleep = ms => new Promise(r => setTimeout(r, ms));
    async function confirmar(){
      for (let k = 0; k < 20; k++) {
        const m = document.getElementById('confirmar');
        if (m && !m.classList.contains('hidden')) { const b = document.getElementById('confirmar-sim'); if (b) { b.click(); return true; } }
        await sleep(100);
      }
      return false;
    }
    try {
      if (a === 'reset') {
        const b = document.querySelector('button.eco-reset');
        if (!b) return res(false, 'Abra o Modo Economia nessa conta');
        b.click(); await confirmar(); await sleep(300);
        return res(true, 'Sessão zerada');
      }
      if (a === 'vender') {
        const abas = document.querySelector('#eco-cofre .eco-abas');
        const antes = abas ? abas.getAttribute('data-aba') : '';
        const tab = document.querySelector('[data-eco-aba="depot"]');
        if (!tab) return res(false, 'Abra o Modo Economia nessa conta');
        if (antes !== 'depot') { tab.click(); await sleep(400); }
        let btn = null;
        for (let k = 0; k < 20 && !btn; k++) {
          btn = [...document.querySelectorAll('.mk-vender-tudo .mk-acao')].find(x => /vender/i.test(x.textContent || ''));
          if (!btn) await sleep(150);
        }
        const info = TX(Q('.mk-vt-info'));
        const volta = () => { if (antes && antes !== 'depot') { const t2 = document.querySelector('[data-eco-aba="' + antes + '"]'); if (t2) t2.click(); } };
        if (!btn) { volta(); return res(false, 'Depot vazio'); }
        btn.click();
        const ok = await confirmar();
        await sleep(700);
        volta();
        const m = /([\d.]+)\s*para vender.*?rende\s*([\d.]+)/i.exec(info);
        return res(ok, ok ? (m ? 'Vendeu ' + m[1] + ' · +' + m[2] + ' de ouro' : 'Depot vendido') : 'O jogo não pediu confirmação');
      }
      res(false, 'Ação desconhecida');
    } catch (e) { res(false, 'Erro: ' + e); }
  };
})();"#;

// Comandos da barra viram uma "navegação" falsa para https://hub.cmd/..., que o app intercepta e cancela.
const CMD_PREFIX: &str = "https://hub.cmd/";

fn toolbar_html(names: &[String], insta: bool) -> String {
    let up = r#"<button id="up" onclick="send('update')" title="Baixar a versão nova no GitHub" style="display:none;background:#2f8f4e;color:#fff">⬆ Nova versão</button>"#;
    let insta = if insta { format!(r#"<span class="sp"></span><button id="ig" onclick="send('insta')" title="Me segue no Instagram: @{INSTA}"><span class="ap">quer me<br>apoiar?</span><span class="ic"><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="5"/><circle cx="12" cy="12" r="4"/><circle cx="17.5" cy="6.5" r="0.6" fill="currentColor"/></svg></span></button>"#) } else { String::new() };
    let names: Vec<String> = names.to_vec();
    let tabs: String = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let n = n.replace('<', "&lt;").replace('>', "&gt;");
            format!(r#"<button class="tab" id="t{i}" onclick="send('tab:{i}')" ondblclick="ren({i})" title="Ctrl+{k} · duplo clique para renomear"><span class="k">{k}</span><span class="nm" id="n{i}">{n}</span><span class="r" title="Recarregar esta conta" onclick="event.stopPropagation();send('reload:{i}')">↻</span></button>"#, k = i + 1)
        })
        .collect();
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><style>
*{{box-sizing:border-box}}
html,body{{margin:0;height:100%;background:#1b1418;color:#eee;font:13px 'Segoe UI',system-ui,sans-serif;overflow:hidden;user-select:none}}
.bar{{display:flex;align-items:center;gap:6px;height:100%;padding:0 8px}}
.brand{{font-weight:700;color:#f5c542;margin-right:6px;white-space:nowrap}}
button{{border:0;border-radius:6px;background:#3a2a33;color:#ddd;height:28px;padding:0 10px;font:inherit;cursor:pointer;display:flex;align-items:center;gap:6px;white-space:nowrap}}
button:hover{{background:#4b3642}}
.tab.on{{background:#7b4fd6;color:#fff}}
#rt.on{{background:#e05a5a;color:#fff}}
#lvb.on{{background:#7b4fd6;color:#fff}}
#ig{{background:transparent;padding:0 4px;gap:7px;color:#8f7a8a}}
#ig:hover{{background:transparent;color:#e9d9e4}}
#ig .ap{{font:600 11px/12px 'Segoe UI',sans-serif;text-align:right;letter-spacing:.02em;color:#ff9fd8}}
#ig:hover .ap{{color:#ffd1ec}}
#ig .ic{{display:flex;align-items:center;justify-content:center;width:24px;height:24px;border-radius:7px;color:#fff;background:linear-gradient(135deg,#7b4fd6,#c13584 60%,#f5a142);opacity:.85;transition:transform .15s,opacity .15s}}
#ig:hover .ic{{opacity:1;transform:scale(1.08)}}
.tab.drop{{box-shadow:0 0 0 2px #f5c542 inset}}
.tab.drop .nm::after{{content:' ★';color:#f5c542}}
.tab.kick{{background:#7a1f2b;color:#fff;box-shadow:0 0 0 2px #ff6b6b inset}}
.tab.kick .nm::before{{content:'⚠ '}}
.tab.low{{box-shadow:0 0 0 2px #f5a142 inset}}
.tab.low .nm::before{{content:'🎒 '}}
.tab.top{{box-shadow:0 0 0 2px #6ee7a0 inset}}
.tab.top .nm::before{{content:'🏆 '}}
.k{{font-size:11px;opacity:.6}}
.r{{opacity:.55;padding:0 2px}} .r:hover{{opacity:1}}
.sp{{flex:1}}
#g.on{{background:#d6a63a;color:#1b1418}}
</style></head><body><div class="bar">
<span class="brand">PokeIdle Hub</span>{tabs}
{insta}{up}<span class="sp"></span>
<button id="twx" onclick="send('twcancel')" style="display:none;background:#9146ff;color:#fff">✕ Fechar</button>
<button id="g" onclick="send('grid')" title="Ctrl+G">▦ Grade</button>
<button id="lvb" onclick="send('livespanel')" title="Escolher quais lives da Twitch e da Kick ficam ligadas">📺 Lives</button>
<button id="rt" onclick="send('rotom')" title="Rotom Sniper da conta aberta (Ctrl+P)">🎯 Rotom</button>
<button onclick="send('reload:all')" title="Recarregar todas">↻ Todas</button>
<button id="dm" onclick="send('dmode')" title="Como seu nick aparece no Discord (clique para trocar)">Discord: mostrar</button>
<button id="mb" onclick="send('taskmgr')" title="Gerenciador do motor: RAM e CPU de cada página (contas, lives...)">📊 <span id="mem"></span></button>
<button onclick="send('report')" title="Enviar um relatório para o desenvolvedor (1 clique)">🐞</button>
<button onclick="send('config')" title="Abrir pasta de configuração">⚙</button>
</div><script>
function send(m){{
  var t=/^tab:(\d+)$/.exec(m); if(t) window.__state(+t[1],false);
  if(m==='grid') window.__state(window.__a||0,!window.__g);
  window.ipc.postMessage(m);
}}
window.__state=function(active,grid){{
  window.__a=active; window.__g=grid;
  document.querySelectorAll('.tab').forEach((b,i)=>b.classList.toggle('on',!grid&&i===active));
  document.getElementById('g').classList.toggle('on',grid);
}};
window.__update=function(tag){{var b=document.getElementById('up');b.textContent='⬆ Nova versão '+tag;b.style.display='flex';}};
window.__rotomMsg=function(){{var b=document.getElementById('rt');b.textContent='🎯 sem janela';setTimeout(function(){{b.textContent='🎯 Rotom'}},2500);}};
window.__rotom=function(on){{document.getElementById('rt').classList.toggle('on',!!on);}};
window.__livesp=function(on){{document.getElementById('lvb').classList.toggle('on',!!on);}};
window.__mem=function(t,tip){{var e=document.getElementById('mem'); if(e) e.textContent=t; var b=document.getElementById('mb'); if(b) b.title=tip;}};
window.__dmode=function(t){{document.getElementById('dm').textContent='Discord: '+t;}};
window.__twl=function(on){{document.getElementById('twx').style.display=on?'flex':'none';}};
window.__kick=function(i,on){{var b=document.getElementById('t'+i); if(b) b.classList.toggle('kick',!!on);}};
window.__low=function(i,t){{var b=document.getElementById('t'+i); if(!b) return; b.classList.toggle('low',!!t); b.title=t?('Acabando: '+t):('Ctrl+'+(i+1)+' · duplo clique para renomear');}};
window.__top=function(i,on){{var b=document.getElementById('t'+i); if(b) b.classList.toggle('top',!!on);}};
window.__drop=function(i,on){{var b=document.getElementById('t'+i); if(b) b.classList.toggle('drop',!!on);}};
window.__setName=function(i,n){{var e=document.getElementById('n'+i); if(e&&!e.querySelector('input')) e.textContent=n;}};
function ren(i){{
  var sp=document.getElementById('n'+i); if(sp.querySelector('input')) return;
  var old=sp.textContent, inp=document.createElement('input');
  inp.value=old; inp.style.cssText='width:110px;font:inherit;background:#1b1418;color:#fff;border:1px solid #7b4fd6;border-radius:4px;padding:1px 4px';
  sp.textContent=''; sp.appendChild(inp); inp.focus(); inp.select();
  var done=false;
  function fin(save){{ if(done) return; done=true; var v=inp.value.trim(); sp.textContent=save?(v||old):old; if(save) send('rename:'+i+':'+encodeURIComponent(v)); }}
  inp.onkeydown=function(e){{ e.stopPropagation(); if(e.key==='Enter') fin(true); else if(e.key==='Escape') fin(false); }};
  inp.onclick=function(e){{e.stopPropagation()}};
  inp.onblur=function(){{fin(true)}};
}}
window.addEventListener('keydown',e=>{{
  if(e.ctrlKey&&e.key>='1'&&e.key<='9'){{send('tab:'+(+e.key-1));e.preventDefault()}}
  else if(e.ctrlKey&&(e.key==='g'||e.key==='G')){{send('grid');e.preventDefault()}}
  else if(e.ctrlKey&&(e.key==='p'||e.key==='P')){{send('rotom');e.preventDefault()}}
}});
</script></body></html>"#
    )
}

const DASH_HTML: &str = r#"<!doctype html><html><head><meta charset="utf-8"><style>
*{box-sizing:border-box}
html,body{margin:0;height:100%;background:#140f13;color:#eee;font:14px 'Segoe UI',system-ui,sans-serif;overflow:hidden}
#g{display:grid;grid-template-columns:1fr 1fr;grid-auto-rows:1fr;gap:10px;height:100%;padding:10px}
.c{background:#2a1d25;border:2px solid #4b3642;border-radius:12px;padding:10px 14px;display:flex;flex-direction:column;gap:8px;cursor:pointer;min-height:0;overflow:auto;transition:border-color .15s}
.c::-webkit-scrollbar{width:6px}.c::-webkit-scrollbar-thumb{background:#4b3642;border-radius:3px}
.c:hover{border-color:#7b4fd6}
.h{display:flex;align-items:baseline;gap:10px;flex-wrap:wrap}
.num{font-size:12px;color:#a58ea0;background:#3a2a33;border-radius:5px;padding:1px 7px}
.nick{font-size:20px;font-weight:700;color:#f5c542}
.hunt{color:#d8c7d2}
.sp{flex:1}
.tm{font-weight:600;color:#7ee08a}
.tm::before{content:'';display:inline-block;width:8px;height:8px;border-radius:50%;background:#3fbf55;margin-right:6px;vertical-align:1px}
.bonus{color:#b9a2ff;font-weight:600}
.st{display:grid;grid-template-columns:repeat(auto-fit,minmax(104px,1fr));gap:8px}
.s{background:#1b1418;border-radius:8px;padding:8px 10px;min-width:0}
.s .l{font-size:11px;letter-spacing:.04em;color:#a58ea0;text-transform:uppercase;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.s .v{font-size:clamp(15px,2vw,24px);font-weight:700;margin-top:2px;white-space:nowrap;overflow:hidden;text-overflow:clip}
.s .r{font-size:13px;color:#e0a5ff;white-space:nowrap;overflow:hidden;text-overflow:clip}
.acts{display:flex;gap:6px;margin-left:4px}
.ab{background:transparent;color:#d8c7d2;border:1px solid #4b3642;border-radius:6px;padding:2px 9px;font:600 12px 'Segoe UI',system-ui,sans-serif;cursor:pointer;white-space:nowrap}
.ab:hover{background:#2a1d25}
.ab.conf{background:#f5c542;color:#1b1418;border-color:#f5c542}
.ab.ok{color:#8be28f;border-color:#3b6b3e}
.ab.err{color:#ff9b9b;border-color:#7a3434}
.ab.run{opacity:.6;cursor:wait}
.s .x{font-size:11px;color:#9a8a95;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.neg .v,.neg .r{color:#ff7a7a}
.pos .v{color:#8be28f}
.it{display:flex;gap:8px;flex-wrap:wrap;align-items:center}
.row{display:flex;gap:18px;flex-wrap:wrap;align-items:center}
.i{display:flex;align-items:center;gap:6px;background:#1b1418;border-radius:8px;padding:5px 10px 5px 6px;font-weight:700}
.i img{width:28px;height:28px;image-rendering:pixelated}
.i.low{outline:2px solid #ff7a7a;color:#ff9a9a}
.bars{display:grid;grid-template-columns:repeat(3,1fr);gap:8px}
.b{background:#1b1418;border-radius:8px;padding:7px 10px;min-width:0}
.b .t{display:flex;justify-content:space-between;gap:8px;font-size:12px;color:#d8c7d2;white-space:nowrap;overflow:hidden}
.b .t>span:first-child{overflow:hidden;text-overflow:ellipsis}
.b .t b{color:#fff}
.bar{height:8px;border-radius:4px;background:#3a2a33;margin-top:5px;overflow:hidden}
.bar>i{display:block;height:100%;border-radius:4px}
.bar.xp>i{background:linear-gradient(90deg,#4aa3ff,#7ec8ff)}
.bar.hp>i{background:linear-gradient(90deg,#3fbf55,#8be28f)}
.bar.hp.lowhp>i{background:#ff6b6b}
.bon{display:flex;gap:6px;flex-wrap:wrap}
.chip{font-size:11px;background:#33244a;color:#d9c8ff;border:1px solid #5b3f8f;border-radius:999px;padding:1px 8px;white-space:nowrap}
.chip.dim{background:transparent;color:#7d6b78;border-color:#3a2a33}
.fd{display:flex;gap:8px;align-items:center;flex-wrap:wrap}
.fd .lbl{font-size:11px;letter-spacing:.04em;color:#a58ea0;text-transform:uppercase}
.fd .i{background:#2e2410;border:1px solid #6b5520}
.rare{font-size:12px;color:#f5c542;font-weight:600}
.c.alert{border-color:#f5c542;box-shadow:0 0 18px rgba(245,197,66,.35)}
.c.kicked{border-color:#ff6b6b;box-shadow:0 0 18px rgba(255,107,107,.35)}
.warn{background:#5a1a24;color:#ffd1d1;border:1px solid #ff6b6b;border-radius:8px;padding:6px 10px;font-size:13px;font-weight:600}
.newdrop{background:#f5c542;color:#1b1418;font-weight:800;border-radius:6px;padding:2px 10px;font-size:13px}
.tw{display:flex;align-items:center;gap:8px;font-size:12px}
.tw .dot{width:8px;height:8px;border-radius:50%;background:#6f5f69;display:inline-block}
.tw.ok .dot{background:#3fbf55}.tw.wait .dot{background:#f5c542}.tw.bad .dot{background:#ff6b6b}
.tw b{color:#c9b3ff}
.twbtn{background:#9146ff;color:#fff;border:0;border-radius:6px;padding:3px 10px;font:inherit;font-size:12px;font-weight:600;cursor:pointer}
.twbtn:hover{background:#a970ff}
.bestw{display:flex;flex-direction:column;gap:6px}
.best .tag.iv.hi{color:#1b1418;background:linear-gradient(90deg,#f5c542,#ffe08a);font-weight:800;box-shadow:0 0 8px rgba(245,197,66,.55)}
.best .hora{font-size:12px;color:#c9b6c4;white-space:nowrap}
.best{flex-wrap:wrap;row-gap:4px}
.best .tag,.best .bn,.best .nota,.best .lbl{white-space:nowrap}
.best.prev{border-color:#4b3642;padding:4px 12px;font-size:12px;opacity:.85}
.best.prev img{width:28px;height:28px}
.best.prev .nota{font-size:13px}
.shy{color:#f5c542}
.shy .sx{font-size:14px}
.shy .sl{font-size:12px;font-weight:600;color:#c9b6c4}
.best .ivs{display:flex;gap:4px;flex-wrap:wrap}
.best .ivc{font-size:11px;color:#a58ea0;background:#2a1d25;border-radius:4px;padding:1px 5px;white-space:nowrap}
.best .ivc.hi{color:#1b1418;background:#f5c542;font-weight:800}
.best .fin{font-size:12px;font-weight:700;border-radius:5px;padding:2px 7px;white-space:nowrap}
.best .nota.fin{font-size:15px;padding:1px 8px}
.best.prev .nota.fin{font-size:13px}
.best .fin.ok{color:#0f2a17;background:linear-gradient(90deg,#6ee7a0,#b6f5c9);box-shadow:0 0 8px rgba(110,231,160,.45)}
.best .fin.no{color:#a58ea0;background:#2a1d25;font-weight:600}
.best .fin.wait{color:#a58ea0;background:transparent;border:1px dashed #4b3642;font-weight:500}
.topb{background:#123a22;color:#c9ffd9;border:1px solid #6ee7a0;border-radius:8px;padding:6px 10px;font-size:13px;font-weight:700}
.lowb{background:#4a3410;color:#ffe2a8;border:1px solid #f5a142;border-radius:8px;padding:6px 10px;font-size:13px;font-weight:600}
.best{display:flex;align-items:center;gap:10px;background:#1b1418;border:1px solid #6b5520;border-radius:8px;padding:6px 12px;font-size:13px}
.best img{width:40px;height:40px;image-rendering:pixelated}
.best .bn{font-weight:700;color:#fff}
.best .nota{font-weight:800;color:#f5c542;font-size:15px}
.best .tag{font-size:11px;color:#a58ea0;background:#2a1d25;border-radius:4px;padding:1px 6px}
.best .lbl{font-size:11px;letter-spacing:.04em;color:#a58ea0;text-transform:uppercase}
.off{color:#a58ea0;margin:auto;text-align:center;line-height:1.6}
.age{font-size:11px;color:#6f5f69}
.ed{position:relative;outline:1px dashed #7b4fd6;outline-offset:2px;border-radius:6px}
.off-ed{opacity:.35}
.off-ed>*:not(.edx){filter:grayscale(1)}
.edx{position:absolute;top:-8px;right:-8px;z-index:5;width:20px;height:20px;border-radius:50%;border:0;background:#e05a5a;color:#fff;font:700 12px/20px 'Segoe UI',sans-serif;padding:0;cursor:pointer;opacity:1!important;filter:none!important}
.off-ed>.edx{background:#3fbf55}
#edb{position:fixed;right:14px;bottom:14px;z-index:20;border:1px solid #4b3642;background:#2a1d25;color:#d8c7d2;border-radius:18px;padding:6px 12px;font:600 12px 'Segoe UI',sans-serif;cursor:pointer;opacity:.55}
#edb:hover{opacity:1}
#edbar{position:fixed;left:50%;bottom:12px;transform:translateX(-50%);z-index:20;display:flex;gap:8px;align-items:center;background:#1b1418;border:1px solid #7b4fd6;border-radius:12px;padding:8px 12px;box-shadow:0 6px 24px #0008;font-size:12px;color:#d8c7d2;white-space:nowrap}
#edbar button{border:1px solid #4b3642;background:#2a1d25;color:#e8dfe6;border-radius:6px;padding:4px 10px;font:600 12px 'Segoe UI',sans-serif;cursor:pointer}
#edbar .ok{background:#7b4fd6;border-color:#7b4fd6;color:#fff}
</style></head><body><div id="g"></div><script>
var NAMES=__NAMES__, DATA=[], SEEN=[], BASE=[], ALERT=[], TW=__TWI__, KK=__KKI__, LV=[];
function sdSprite(n){ var id=String(n||'').toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g,'').replace(/♀/g,'f').replace(/♂/g,'m').replace(/[^a-z0-9]/g,''); return id?'https://play.pokemonshowdown.com/sprites/ani/'+id+'.gif':''; }
// números no formato do jogo: "5.397.479", "−197.020", "7.406.851/h", "0,0/h"
function pnum(x){ var t=String(x||'').replace(/\/h.*$/,'').replace(/\s/g,''); var neg=/^[−-]/.test(t); t=t.replace(/^[−+-]/,'').replace(/\./g,'').replace(',','.'); var v=parseFloat(t)||0; return neg?-v:v; }
function fmtN(v){ var r=Math.round(v), s=Math.abs(r).toLocaleString('pt-BR'); return (r<0?'−':'')+s; }
function tsec(t){ var p=String(t).split(':').map(Number); var s=0; p.forEach(function(x){ s=s*60+(x||0); }); return s; }
function fmtT(s){ s=Math.floor(s); var h=Math.floor(s/3600), m=Math.floor(s%3600/60), x=s%60; function z(n){return (n<10?'0':'')+n;} return h? h+':'+z(m)+':'+z(x) : m+':'+z(x); }
setInterval(function(){
  var now=Date.now();
  document.querySelectorAll('.v[data-rate]').forEach(function(e){
    var dt=(now-(+e.getAttribute('data-t0')))/3600000; e.setAttribute('data-full',fmtN(+e.getAttribute('data-base') + (+e.getAttribute('data-rate'))*dt)); fit(e);
  });
  document.querySelectorAll('.tm[data-sec]').forEach(function(e){
    e.textContent=fmtT(+e.getAttribute('data-sec') + (now-(+e.getAttribute('data-t0')))/1000);
  });
  document.querySelectorAll('.b[data-rate]').forEach(function(w){
    var a=+w.getAttribute('data-xa'), b=+w.getAttribute('data-xb'), dt=(now-(+w.getAttribute('data-t0')))/3600000;
    var cur=Math.min(b, a + (+w.getAttribute('data-rate'))*dt), pct=Math.max(0,Math.min(100,cur/b*100));
    var sp=w.querySelector('.t>span:last-child'); if(sp) sp.textContent=fmtN(cur)+' / '+fmtN(b)+'  ·  '+pct.toFixed(1).replace('.',',')+'%';
    var f=w.querySelector('.bar>i'); if(f) f.style.width=pct+'%';
  });
}, 1000);
function lgBtn(txt,msg,on){ var b=el('button','twbtn',txt); b.onclick=function(e){e.stopPropagation(); window.ipc.postMessage(msg);};
  if(on){ b.style.background='transparent'; b.style.border='1px solid #4b3642'; b.style.color='#c9b3ff'; } return b; }
function contasLine(i){
  var w=el('div','tw'), t=TW[i], k=KK[i];
  var s=el('span'); var a=el('b',null,'Twitch '); a.style.color='#bf94ff'; s.appendChild(a); s.appendChild(document.createTextNode(t?t:'não conectada'));
  w.appendChild(s); w.appendChild(lgBtn(t?'Trocar':'Conectar','twlogin:'+i,!!t));
  var s2=el('span'); s2.style.marginLeft='10px'; var b=el('b',null,'Kick '); b.style.color='#53fc18'; s2.appendChild(b); s2.appendChild(document.createTextNode(k?'conectada':'não conectada'));
  w.appendChild(s2); var kb=lgBtn(k?'Trocar':'Conectar','kicklogin:'+i,!!k); if(!k){kb.style.background='#53fc18'; kb.style.color='#0b0e0f';} w.appendChild(kb);
  return w;
}
function livesLine(i){
  var w=el('div','tw'), m=LV[i]||{}, ks=Object.keys(m), ok=0;
  w.appendChild(el('span','dot'));
  if(!ks.length){ w.appendChild(el('span',null,'📺 Nenhuma live ligada')); w.appendChild(lgBtn('Escolher lives','livespanel',true)); return w; }
  var s=el('span'); s.appendChild(el('b',null,'📺 '));
  ks.forEach(function(k,j){ var x=m[k]||{}, nm=k.split(':')[1]||k, c=el('span'); if(x.st==='ok') ok++;
    c.textContent=(j?' · ':'')+nm+(x.st==='ok'?' ✓'+(x.q?' '+x.q:''):(x.st==='offline'?' (offline)':' …'));
    c.style.color=x.st==='ok'?(k.indexOf('kick:')===0?'#9be37a':'#c9b3ff'):'#a58ea0'; s.appendChild(c); });
  w.appendChild(s); w.className='tw '+(ok?'ok':'wait');
  var vb=lgBtn('👁 Ver','liveshow:'+i,true); vb.title='Mostrar a live aqui (para resgatar pontos). Feche no ✕ lá em cima.'; w.appendChild(vb);
  return w;
}
// Botões "Reset" e "Vender depot" do cartão: 1º clique pede confirmação, 2º executa no jogo.
var ACT=[];
function actBtns(i,d){
  var w=el('span','acts'), now=Date.now(), st=ACT[i]||{};
  function mk(a,txt,tip){
    var b=el('button','ab'), s=st[a];
    if(s&&s.until>now){ b.textContent=s.txt; b.className='ab '+s.cls; if(s.tip) b.title=s.tip; }
    else { b.textContent=txt; b.title=tip; }
    b.onclick=function(e){ e.stopPropagation(); var s=(ACT[i]||{})[a];
      if(s&&s.cls==='run'&&s.until>Date.now()) return;
      if(s&&s.cls==='conf'&&s.until>Date.now()){ setAct(i,a,'Fazendo…','run',15000); window.ipc.postMessage('acao:'+i+':'+a); }
      else setAct(i,a,a==='vender'?'Vender tudo? Clique de novo':'Zerar? Clique de novo','conf',4000);
    };
    return b;
  }
  w.appendChild(mk('reset','↺ Reset','Zerar os contadores da sessão desta conta (igual ao Reset do jogo)'));
  var n=d.depotN&&d.depotN!=='0'?' ('+d.depotN+')':'';
  w.appendChild(mk('vender','💰 Vender depot'+n,'Vender todo o Depot desta conta (igual ao "Vender todo o Depot" do jogo; a Coleção fica)'));
  return w;
}
function setAct(i,a,txt,cls,ms,tip){ if(!ACT[i]) ACT[i]={}; ACT[i][a]={txt:txt,cls:cls,until:Date.now()+ms,tip:tip||''}; render(i);
  setTimeout(function(){ var s=(ACT[i]||{})[a]; if(s&&s.until<=Date.now()) render(i); }, ms+50); }
window.__acao=function(i,r){ r=r||{}; setAct(i,r.a,(r.ok?'✓ ':'✕ ')+(r.msg||''),r.ok?'ok':'err',6000,r.msg); };

// Número grande que não cabe no bloco vira "99,17 mi" (o valor inteiro fica no tooltip)
function fmtC(v){ var a=Math.abs(v), s=v<0?'−':'', u=[[1e12,' tri'],[1e9,' bi'],[1e6,' mi'],[1e3,' mil']];
  for(var k=0;k<u.length;k++) if(a>=u[k][0]) return s+(a/u[k][0]).toFixed(a/u[k][0]>=100?0:(a/u[k][0]>=10?1:2)).replace('.',',')+u[k][1];
  return fmtN(v); }
function fit(e){
  var full=e.getAttribute('data-full')||e.textContent; e.setAttribute('data-full',full); e.textContent=full; e.title=''; e.style.fontSize='';
  if(!e.clientWidth || e.scrollWidth<=e.clientWidth+1 || !/\d/.test(full)) return;
  var h=/\/h$/.test(full); e.textContent=fmtC(pnum(full))+(h?'/h':''); e.title=full;
  // ainda não coube: diminui a letra até caber (mínimo 11px)
  var fs=parseFloat(getComputedStyle(e).fontSize)||16;
  while(e.scrollWidth>e.clientWidth+1 && fs>11){ fs-=1; e.style.fontSize=fs+'px'; }
}
function fitAll(){ document.querySelectorAll('.s .v,.s .r').forEach(fit); }
window.addEventListener('resize',fitAll);
var LOW=[], TOP=[], TOPBASE=[];
function bestFinal(b){ if(!b||!b.fin) return null; var f=function(t){return parseFloat(String(t).replace(/\./g,'').replace(',','.'))||0;};
  if(!b.fin.length) return {v:f(b.n), t:b.name+' '+b.n};
  var m=null; b.fin.forEach(function(x){ var v=f(x.n); if(!m||v>m.v) m={v:v, t:b.name+' → '+x.nome+' '+x.n}; }); return m; }
function foundSig(d){ if(!d||!d.found) return null; var t=0; d.found.forEach(function(x){ if(!x.shiny) t+=parseInt(String(x.c).replace(/\D+/g,''),10)||0; }); return t; }
var g=document.getElementById('g');
// ---------- ✏️ Personalizar: esconder partes da grade (vale para todos os cartões; fica salvo no config.json) ----------
var OCULTA=new Set(__OCULTA__), EDIT=false;
function renderAll(){ for(var k=0;k<NAMES.length;k++) render(k); }
function salvarOculta(){ window.ipc.postMessage('gradeoculta:'+JSON.stringify(Array.from(OCULTA))); }
function sec(key,node,label){
  if(!node) return null;
  var off=OCULTA.has(key);
  if(!EDIT) return off?null:node;
  node.classList.add('ed'); if(off) node.classList.add('off-ed');
  var x=el('button','edx',off?'+':'✕'); x.title=(off?'Mostrar: ':'Esconder: ')+label;
  x.onclick=function(e){ e.stopPropagation(); if(OCULTA.has(key)) OCULTA.delete(key); else OCULTA.add(key); salvarOculta(); renderAll(); edBar(); };
  node.appendChild(x); return node;
}
function add(par,key,node,label){ var n=sec(key,node,label); if(n) par.appendChild(n); return n; }
function semImg(){ return OCULTA.has('imgs'); }
function edBar(){
  var b=document.getElementById('edbar'); if(b) b.remove();
  var eb=document.getElementById('edb'); if(!eb){ eb=el('button',null,'✏️ Personalizar'); eb.id='edb'; eb.title='Esconder partes da grade (deixa mais leve e limpa)'; eb.onclick=function(){ EDIT=true; renderAll(); edBar(); }; document.body.appendChild(eb); }
  eb.style.display=EDIT?'none':'';
  if(!EDIT) return;
  b=el('div'); b.id='edbar';
  b.appendChild(el('span',null,'✕ esconde · + mostra de volta · vale para todas as contas'));
  var im=el('button',null,semImg()?'🖼 Imagens: desligadas':'🖼 Imagens: ligadas'); im.title='Sem as imagens dos Pokémon e dos itens (mais leve)';
  im.onclick=function(){ if(semImg()) OCULTA.delete('imgs'); else OCULTA.add('imgs'); salvarOculta(); renderAll(); edBar(); }; b.appendChild(im);
  var lv=el('button',null,'⚡ Ultra leve'); lv.title='Esconde tudo que não é número: imagens, capturas, achados, contas, lives e bônus';
  lv.onclick=function(){ ['imgs','best','prev','achados','contas','lives','bon','acts','bar:hp'].forEach(function(k){OCULTA.add(k);}); salvarOculta(); renderAll(); edBar(); }; b.appendChild(lv);
  var rs=el('button',null,'Mostrar tudo'); rs.onclick=function(){ OCULTA.clear(); salvarOculta(); renderAll(); edBar(); }; b.appendChild(rs);
  var ok=el('button','ok','✓ Pronto'); ok.onclick=function(){ EDIT=false; renderAll(); edBar(); }; b.appendChild(ok);
  document.body.appendChild(b);
}
setTimeout(edBar,0);
function el(t,c,txt){var e=document.createElement(t); if(c) e.className=c; if(txt!=null) e.textContent=txt; return e;}
function render(i){
  var c=document.getElementById('c'+i);
  if(!c){ c=el('div','c'); c.id='c'+i; c.onclick=function(){ if(!EDIT) window.ipc.postMessage('tab:'+i); }; g.appendChild(c); }
  c.textContent='';
  var d=DATA[i]||{};
  c.classList.toggle('alert',!!ALERT[i]);
  c.classList.toggle('kicked',!!(d.kick));
  var h=el('div','h'); h.appendChild(el('span','num',String(i+1))); h.appendChild(el('span','nick',NAMES[i]||('Conta '+(i+1))));
  if(d.hunt) add(h,'hunt',el('span','hunt',d.hunt),'onde está caçando');
  h.appendChild(el('span','sp'));
  if(ALERT[i]) add(h,'avisos',el('span','newdrop','★ Novo drop raro!'),'avisos de drop e de itens acabando');
  if(d.bonus) add(h,'bonusxp',el('span','bonus','XP '+d.bonus),'bônus de XP total');
  if(d.timer){ var tme=el('span','tm',d.timer); tme.setAttribute('data-sec',String(tsec(d.timer))); tme.setAttribute('data-t0',String(SEEN[i]||Date.now())); add(h,'timer',tme,'tempo de sessão'); }
  if(d.ok) add(h,'acts',actBtns(i,d),'botões Reset e Vender depot');
  c.appendChild(h);
  if(LOW[i]&&LOW[i].length) add(c,'avisos',el('div','lowb','🎒 Acabando: '+LOW[i].join(' · ')),'avisos de drop e de itens acabando');
  if(d.kick) c.appendChild(el('div','warn','⚠ Conta desconectada: aberta em outro lugar. O farm desta conta pode ter parado. Clique para abrir.'));
  var dup=[]; NAMES.forEach(function(n,j){ if(j!==i && n && n===NAMES[i] && !/^Conta \d+$/.test(n)) dup.push(j+1); });
  if(dup.length) c.appendChild(el('div','warn','⚠ Mesma conta da aba '+dup.join(', ')+': uma derruba a outra. Entre com outro alt numa delas.'));
  add(c,'contas',contasLine(i),'Twitch e Kick conectadas');
  add(c,'lives',livesLine(i),'lives assistindo');
  if(d.bon&&d.bon.length){
    var bn=el('div','bon');
    d.bon.forEach(function(t){ bn.appendChild(el('span','chip'+(/conectar|vincular|ativar|assista/i.test(t)?' dim':''),t)); });
    add(c,'bon',bn,'bônus ativos (VIP, Guild, Twitch…)');
  }
  var bars=el('div','bars');
  function num(x){return parseFloat(String(x).replace(/\./g,'').replace(',','.'))||0;}
  function bar(title,val,kind,rate){
    var w=el('div','b'), t=el('div','t'), parts=String(val||'').split('/');
    var a=num(parts[0]), b=num(parts[1]), pct=b>0?Math.max(0,Math.min(100,a/b*100)):0;
    var lb=el('span'); lb.appendChild(el('b',null,title)); t.appendChild(lb);
    var vs=el('span',null,val?(fmtN(a)+' / '+fmtN(b)+'  ·  '+pct.toFixed(1).replace('.',',')+'%'):'—');
    t.appendChild(vs);
    w.appendChild(t);
    var bb=el('div','bar '+kind+(kind==='hp'&&pct<30?' lowhp':'')), fill=el('i'); fill.style.width=pct+'%'; bb.appendChild(fill); w.appendChild(bb);
    if(rate>0 && b>0){ w.setAttribute('data-xa',String(a)); w.setAttribute('data-xb',String(b)); w.setAttribute('data-rate',String(rate)); w.setAttribute('data-t0',String(SEEN[i]||Date.now())); }
    return w;
  }
  // "upa em X": usa o texto do jogo ("Nv 152 em 8m 20s"); se faltar, calcula pelo XP/h
  function stat(re){ var r=null; (d.stats||[]).forEach(function(s){ if(!r&&re.test(s.l)) r=s; }); return r; }
  function fmtH(h){ if(!(h>0)||!isFinite(h)) return ''; var m=Math.round(h*60); if(m<1) return 'menos de 1m'; var hh=Math.floor(m/60), mm=m%60; return hh? hh+'h '+mm+'m' : mm+'m'; }
  function eta(st,val){
    if(st&&st.s){ var m=/\bem\s+(.+)$/i.exec(st.s); if(m) return m[1]; }
    var p=String(val||'').split('/'), a=num(p[0]), b=num(p[1]), r=st?num(String(st.r).replace(/\/h.*$/,'')):0;
    return (b>a&&r>0)? fmtH((b-a)/r) : '';
  }
  var eT=eta(stat(/treinador/i), d.pl&&d.pl.xp), eP=eta(stat(/pok[eé]mon/i), d.pk&&d.pk.xp);
  var sT=stat(/treinador/i), sP=stat(/pok[eé]mon/i);
  if(d.pl) add(bars,'bar:treinador',bar('Treinador Nv '+(d.pl.lvl||'?')+(eT?' · upa em '+eT:''),d.pl.xp,'xp',sT?pnum(sT.r):0),'barra do Treinador');
  if(d.pk){
    add(bars,'bar:pokemon',bar((d.pk.name||'Pokémon')+' Nv '+(d.pk.lvl||'?')+(eP?' · upa em '+eP:''),d.pk.xp,'xp',sP?pnum(sP.r):0),'barra do Pokémon');
    if(d.pk.hp){ add(bars,'bar:hp',bar((d.pk.name||'Pokémon')+' · HP',d.pk.hp,'hp'),'barra de HP'); }
  }
  if(bars.children.length) c.appendChild(bars);
  if(!d.ok){
    c.appendChild(el('div','off', DATA[i]===undefined ? 'Carregando…' : 'Fora do Modo Economia\nclique para abrir a conta'));
    return;
  }
  var st=el('div','st');
  (d.stats||[]).forEach(function(s){
    var neg=/^[−-]/.test(s.v), b=el('div','s'+(/lucro/i.test(s.l)?(neg?' neg':' pos'):''));
    b.appendChild(el('div','l',s.l));
    var vv=el('div','v',s.v);
    // conta ao vivo: valor base + taxa/h × tempo desde a leitura (capturas ficam exatas)
    if(s.r && !/captura/i.test(s.l)){ vv.setAttribute('data-base',String(pnum(s.v))); vv.setAttribute('data-rate',String(pnum(s.r))); vv.setAttribute('data-t0',String(SEEN[i]||Date.now())); }
    b.appendChild(vv);
    if(s.r) b.appendChild(el('div','r',s.r)); if(s.x||s.s) b.appendChild(el('div','x',s.s||''));
    add(st,'stat:'+String(s.l).toLowerCase(),b,s.l);
  });
  if(st.children.length) c.appendChild(st);
  setTimeout(function(){ st.querySelectorAll('.v,.r').forEach(fit); },0);
  function capLine(x,cls,label){
    var bc=el('div',cls); bc.appendChild(el('span','lbl',label));
    var bsrc=/prev/.test(cls)||semImg()?'':(x.img||sdSprite(x.name)); if(bsrc){var bim=document.createElement('img'); bim.src=bsrc; bim.onerror=function(){this.remove()}; bc.appendChild(bim);}
    // destaque = nota na última etapa (quando já calculada); a nota atual fica pequena ao lado
    var fl=null; if(x.fin){ if(x.fin.length){ x.fin.forEach(function(f){ var v=num(f.n); if(!fl||v>fl.v) fl={v:v,nome:(f.mega&&!/^mega/i.test(f.nome)?'Mega ':'')+f.nome,n:f.n}; }); } else fl={v:num(x.n),nome:x.name,n:x.n}; }
    if(fl&&fl.nome!==x.name){
      bc.appendChild(el('span','bn',(x.name||'?')+(x.nv?' Nv '+x.nv:'')+' → '+fl.nome));
      var fn=el('span','nota fin '+(fl.v>=3.5?'ok':'no'),'N '+fl.n); fn.title=fl.v>=3.5?'Nota na última etapa: passa de 3,5 (entra no Mercado)':'Nota na última etapa: abaixo de 3,5'; bc.appendChild(fn);
      bc.appendChild(el('span','tag','agora '+x.n));
    } else {
      bc.appendChild(el('span','bn',(x.name||'?')+(x.nv?' Nv '+x.nv:'')));
      var nn=el('span','nota'+(fl?' fin '+(fl.v>=3.5?'ok':'no'):''),'Nota '+x.n); if(fl) nn.title='Já está na última etapa'; bc.appendChild(nn);
    }
    if(x.iv){ var ivn=parseInt(x.iv,10)||0, med=ivn/6;
      var ivt=el('span','tag iv'+(med>=28?' hi':''),(med>=28?'★ ':'')+'IV '+x.iv+' · méd. '+med.toFixed(1).replace('.',','));
      ivt.title='Soma dos 6 IVs (máx. 192). Média 28 ou mais fica em destaque.'; bc.appendChild(ivt); }
    if(x.q) bc.appendChild(el('span','tag','Q '+x.q));
    if(x.p) bc.appendChild(el('span','tag',x.p));
    if(!x.fin&&x.pend) bc.appendChild(el('span','fin wait','calculando última etapa…'));
    if(x.ivs&&x.ivs.length){ var ivw=el('span','ivs'); x.ivs.forEach(function(st){ var ch=el('span','ivc'+(st.v>=28?' hi':''),st.s+' '+st.v); ivw.appendChild(ch); }); bc.appendChild(ivw); }
    if(x.h){ bc.appendChild(el('span','sp')); bc.appendChild(el('span','hora','🕒 '+x.h)); }
    return bc;
  }
  if(d.best&&d.best.n){
    var bw=el('div','bestw'); add(bw,'best',capLine(d.best,'best','Melhor captura'),'Melhor captura');
    if(d.prev&&d.prev.n) add(bw,'prev',capLine(d.prev,'best prev','Última melhor'),'Última melhor captura');
    if(bw.children.length) c.appendChild(bw);
  }
  var row=el('div','row');
  if(d.found&&d.found.length){
    var fd=el('div','fd'); fd.appendChild(el('span','lbl','Achados'+(d.foundIn?' · '+d.foundIn:'')));
    (d.found||[]).forEach(function(x){
      if(x.shiny){ var sh=el('div','i shy'); sh.title=x.n||''; sh.appendChild(el('span','sx','✨'));
        sh.appendChild(el('span','sl',/vistos/i.test((x.campo||'')+(x.n||''))?'shiny vistos':'shiny pegos')); sh.appendChild(el('span',null,x.c)); fd.appendChild(sh); return; }
      var b=el('div','i'); b.title=x.n||'';
      if(x.img&&!semImg()){var im=document.createElement('img'); im.src=x.img; b.appendChild(im);} else if(semImg()) b.appendChild(el('span',null,(x.n||'').split(' ')[0]+' '));
      b.appendChild(el('span',null,'×'+x.c)); fd.appendChild(b);
    });
    add(row,'achados',fd,'Achados e drops raros');
  }
  if(row.children.length) c.appendChild(row);
}
var KEEP=['stats','items','pl','pk','bon','found','rare','hunt','timer','bonus','prev'];
function emptyVal(v){ return v===undefined||v===null||v===''||(Array.isArray(v)&&v.length===0); }
var KICKED=[];
window.__upd=function(i,d){
  var old=DATA[i];
  var k=!!(d&&d.kick); if(k!==!!KICKED[i]){ KICKED[i]=k; window.ipc.postMessage('kick:'+i+':'+(k?1:0)); }
  if(old&&old.ok&&d&&d.ok){
    // o jogo às vezes redesenha o painel no meio da leitura: mantém o último valor bom
    KEEP.forEach(function(k){ if(emptyVal(d[k])&&!emptyVal(old[k])) d[k]=old[k]; });
  }
  var sig=foundSig(d);
  if(sig!==null){
    if(BASE[i]===undefined) BASE[i]=sig;
    else if(sig>BASE[i]){ BASE[i]=sig; ALERT[i]=true; window.ipc.postMessage('drop:'+i); }
    else if(sig<BASE[i]) BASE[i]=sig; // sessão resetada
  }
  // recorde novo que passa de 3,5 na forma final → aviso
  if(d&&d.best&&d.best.k){
    if(TOPBASE[i]===undefined) TOPBASE[i]=d.best.k;
    else if(d.best.k!==TOPBASE[i]){ var bf=bestFinal(d.best); if(bf){ TOPBASE[i]=d.best.k; if(bf.v>=3.5){ TOP[i]=bf.t; window.ipc.postMessage('top:'+i); } } }
  }
  SEEN[i]=Date.now(); DATA[i]=d; render(i);
};
window.__clearTop=function(i){TOP[i]=''; render(i);};
window.__clear=function(i){ALERT[i]=false; render(i);};
window.__low=function(i,l){LOW[i]=l||[]; render(i);};
window.__tw=function(i,t){TW[i]=t; render(i);};
window.__kk=function(i,t){KK[i]=!!t; render(i);};
window.__lv=function(i,m){LV[i]=m||{}; render(i);};
window.__setName=function(i,n){NAMES[i]=n; for(var j=0;j<NAMES.length;j++) render(j);};
for(var i=0;i<NAMES.length;i++) render(i);
if(NAMES.length<=1) g.style.gridTemplateColumns='1fr';
if(NAMES.length>4) g.style.gridTemplateColumns='1fr 1fr 1fr';
</script></body></html>"#;

struct Layout {
    active: usize,
    grid: bool,
}

fn rect(x: i32, y: i32, w: u32, h: u32) -> Rect {
    Rect { position: PhysicalPosition::new(x, y).into(), size: PhysicalSize::new(w.max(1), h.max(1)).into() }
}

const ROTOM_ID: &str = "olccbpdjdkbfgondiiaicmlifhbcggmk";

/// Página do botão da extensão (popup) lida do manifest copiado: "popup.html" etc.
fn ext_popup(folder: &str) -> Option<String> {
    let m = std::fs::read_to_string(base_dir().join("extensoes").join(folder).join("manifest.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(m.trim_start_matches('\u{feff}')).ok()?;
    ["action", "browser_action", "page_action"].iter()
        .find_map(|k| v.get(*k).and_then(|a| a.get("default_popup")).and_then(|x| x.as_str()))
        .or_else(|| v.get("side_panel").and_then(|o| o.get("default_path")).and_then(|x| x.as_str()))
        .or_else(|| v.get("options_ui").and_then(|o| o.get("page")).and_then(|x| x.as_str()))
        .or_else(|| v.get("options_page").and_then(|x| x.as_str()))
        .map(|p| p.trim_start_matches('/').to_string())
}

/// Posição do painel da Rotom: canto superior direito, abaixo da barra.
fn rotom_rect(window: &tao::window::Window) -> Rect {
    let size = window.inner_size();
    let scale = window.scale_factor();
    let tb = (TOOLBAR_H * scale).round() as u32;
    // tamanho do Cockpit da Rotom (1160x760), limitado ao tamanho da janela
    let w = ((1160.0 * scale).round() as u32).min(size.width);
    let h = ((760.0 * scale).round() as u32).min(size.height.saturating_sub(tb));
    rect(size.width.saturating_sub(w) as i32, tb as i32, w, h)
}

fn apply_layout(window: &tao::window::Window, toolbar: &WebView, dash: &WebView, games: &[WebView], lay: &Layout, cfg: &Config, twl: Option<&WebView>) {
    let t = std::time::Instant::now();
    logf!("layout: inicio active={} grid={} twitch_login={}", lay.active, lay.grid, twl.is_some());
    apply_layout_inner(window, toolbar, dash, games, lay, cfg);
    let _ = toolbar.evaluate_script(&format!("window.__twl&&window.__twl({})", twl.is_some()));
    if let Some(l) = twl {
        // tela de login da Twitch por cima de tudo
        let size = window.inner_size();
        let tb = (TOOLBAR_H * window.scale_factor()).round() as u32;
        let _ = dash.set_bounds(rect(OFFSCREEN, tb as i32, size.width, size.height));
        for g in games { let _ = g.set_bounds(rect(OFFSCREEN, tb as i32, size.width, size.height)); }
        let _ = l.set_visible(true);
        let _ = l.set_bounds(rect(0, tb as i32, size.width, size.height.saturating_sub(tb)));
        let _ = l.focus();
    }
    logf!("layout: fim ({} ms)", t.elapsed().as_millis());
}

fn apply_layout_inner(window: &tao::window::Window, toolbar: &WebView, dash: &WebView, games: &[WebView], lay: &Layout, cfg: &Config) {
    let size = window.inner_size();
    let scale = window.scale_factor();
    let tb = (TOOLBAR_H * scale).round() as u32;
    let (w, h) = (size.width, size.height.saturating_sub(tb));
    let _ = toolbar.set_bounds(rect(0, 0, w, tb));

    let pause = cfg.pausar_desenho;
    let low = cfg.memoria_baixa;
    let watch = format!("window.__hubWatch&&window.__hubWatch({})", lay.grid);
    if lay.grid {
        // Painel com as 4 contas; os jogos continuam rodando fora da tela.
        let _ = dash.set_memory_low(false);
        let _ = dash.set_visible(true);
        let _ = dash.set_bounds(rect(0, tb as i32, w, h));
        for g in games {
            let _ = g.set_bounds(rect(OFFSCREEN, tb as i32, w, h));
            if pause { let _ = g.set_visible(false); } if low { let _ = g.set_memory_low(true); }
            let _ = g.evaluate_script(&watch);
        }
        let _ = dash.focus();
    } else {
        let _ = dash.set_bounds(rect(OFFSCREEN, tb as i32, w, h));
        let _ = dash.set_visible(false);
        if low { let _ = dash.set_memory_low(true); }
        for (i, g) in games.iter().enumerate() {
            let _ = g.evaluate_script(&watch);
            if i == lay.active {
                let _ = g.set_memory_low(false);
                let _ = g.set_visible(true);
                let _ = g.set_bounds(rect(0, tb as i32, w, h));
                let _ = g.zoom(cfg.zoom_normal);
                let _ = g.focus();
            } else {
                // Fora da tela. Com pausar_desenho, também para de desenhar (o jogo segue rodando).
                let _ = g.set_bounds(rect(OFFSCREEN, tb as i32, w, h));
                if pause { let _ = g.set_visible(false); } if low { let _ = g.set_memory_low(true); }
            }
        }
    }
    let _ = toolbar.evaluate_script(&format!("window.__state&&window.__state({},{})", lay.active, lay.grid));
}


/// Lê o login da Twitch salvo no perfil da conta (cookies da twitch.tv).
fn tw_creds(wv: &WebView) -> Option<(String, String)> {
    let cookies = wv.cookies_for_url("https://www.twitch.tv/").ok()?;
    let token = cookies.iter().find(|c| c.name() == "auth-token").map(|c| c.value().to_string())?;
    if token.len() < 10 { return None; }
    let login = cookies.iter().find(|c| c.name() == "login").map(|c| c.value().to_string())
        .filter(|l| !l.is_empty())
        .or_else(|| twitch::validate(&token).ok())?;
    Some((login, token))
}

fn display_name(cfg: &Config, nicks: &[Option<String>], i: usize) -> String {
    let manual = cfg.contas.get(i).cloned().unwrap_or_default();
    if !manual.trim().is_empty() && manual != default_name(i) {
        return manual;
    }
    nicks.get(i).cloned().flatten().unwrap_or_else(|| default_name(i))
}

fn push_name(toolbar: &WebView, dash: &WebView, i: usize, name: &str) {
    let js = format!("window.__setName&&window.__setName({},{})", i, serde_json::to_string(name).unwrap());
    let _ = toolbar.evaluate_script(&js);
    let _ = dash.evaluate_script(&js);
}

fn main() {
    log_init();
    std::panic::set_hook(Box::new(|info| { logf!("PANICO: {}", info); }));
    logf!("inicio v{}", VERSAO);
    let mut cfg = load_config();
    logf!("config ok: {} contas, url={}", cfg.contas.len(), cfg.url);
    let base = base_dir();

    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("PokeIdle Hub")
        .with_inner_size(LogicalSize::new(1400.0, 900.0))
        .with_min_inner_size(LogicalSize::new(640.0, 420.0))
        .build(&event_loop)
        .expect("falha ao criar janela");

    // Argumentos do motor: precisam ser IDÊNTICOS para tudo que divide o mesmo motor.
    let mut args = if cfg.flags_extras {
        BROWSER_ARGS.to_string()
    } else {
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection".to_string()
    };
    if cfg.mutar { args.push_str(" --mute-audio"); }

    // motor_unico: 1 pasta/motor, 1 perfil por conta.  Senão: 1 motor inteiro por conta (modo antigo).
    let mut contexts: Vec<WebContext> = if cfg.motor_unico {
        vec![WebContext::new(Some(base.join("motor")))]
    } else {
        (0..cfg.contas.len()).map(|i| WebContext::new(Some(base.join(format!("conta{}", i + 1))))).collect()
    };
    let mut ui_ctx = WebContext::new(None);
    logf!("motor_unico={} args={}", cfg.motor_unico, args);
    let ext_dir = prepare_extensions(&cfg.extensoes);
    let ext_on = ext_dir.is_some(); // precisa ser igual em tudo que divide o motor

    // Barra de cima
    let p = proxy.clone();
    let toolbar = if cfg.motor_unico {
        WebViewBuilder::new_with_web_context(&mut contexts[0]).with_additional_browser_args(args.clone()).with_browser_extensions_enabled(ext_on)
    } else {
        WebViewBuilder::new_with_web_context(&mut ui_ctx)
    }
        .with_html(toolbar_html(&(0..cfg.contas.len()).map(|i| display_name(&cfg, &[], i)).collect::<Vec<_>>(), cfg.mostrar_insta))
        .with_bounds(rect(0, 0, 100, 38))
        .with_ipc_handler({
            let p = proxy.clone();
            move |req| {
                let body = req.body();
                logf!("ipc barra: {}", body.chars().take(80).collect::<String>());
                if let Some(m) = parse_msg(body) { let _ = p.send_event(m); }
            }
        })
        .with_navigation_handler(move |url: String| {
            logf!("barra navegacao: {}", url.chars().take(120).collect::<String>());
            if let Some(cmd) = url.strip_prefix(CMD_PREFIX) {
                if let Some(m) = parse_msg(&pct_decode(cmd)) { let _ = p.send_event(m); }
                return false; // cancela a navegação: a barra continua onde está
            }
            true // deixa carregar a própria barra
        })
        .build_as_child(&window)
        .expect("falha ao criar barra");

    let mut games: Vec<WebView> = Vec::new();
    for i in 0..cfg.contas.len() {
        logf!("criando conta{}", i + 1);
        let p = proxy.clone();
        let mut builder = if cfg.motor_unico {
            WebViewBuilder::new_with_web_context(&mut contexts[0]).with_profile_name(format!("conta{}", i + 1))
        } else {
            WebViewBuilder::new_with_web_context(&mut contexts[i])
        };
        builder = builder.with_browser_extensions_enabled(ext_on);
        if let Some(d) = &ext_dir { builder = builder.with_extensions_path(d.clone()); }
        let wv = builder
            .with_url(cfg.url.clone())
            .with_bounds(rect(OFFSCREEN, 40, 800, 600))
            .with_initialization_script_for_main_only(GAME_SCRIPT, true)
            .with_devtools(true)
            .with_additional_browser_args(args.clone())
            .with_ipc_handler(move |req| {
                let body = req.body();
                if !body.starts_with("stats:") { logf!("ipc conta{}: {}", i + 1, body.chars().take(80).collect::<String>()); }
                if let Some(html) = body.strip_prefix("dump:") {
                    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(base_dir);
                    let f = dir.join(format!("diagnostico-conta{}.html", i + 1));
                    let r = std::fs::write(&f, html);
                    logf!("dump conta{}: {} bytes -> {:?} ({:?})", i + 1, html.len(), f, r.err());
                    return;
                }
                if let Some(j) = body.strip_prefix("stats:") {
                    // valida e normaliza o JSON antes de repassar ao painel
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(j) {
                        let _ = p.send_event(Msg::Stats(i, v.to_string()));
                    }
                    return;
                }
                if let Some(j) = body.strip_prefix("acaores:") {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(j) { let _ = p.send_event(Msg::AcaoRes(i, v)); }
                    return;
                }
                if let Some(nick) = body.strip_prefix("nick:") {
                    let nick: String = nick.trim().chars().take(24).collect();
                    if !nick.is_empty() { let _ = p.send_event(Msg::Nick(i, nick)); }
                } else if let Some(m) = parse_msg(body) {
                    let _ = p.send_event(m);
                }
            })
            .build_as_child(&window);
        let wv = match wv {
            Ok(w) => w,
            Err(e) => { logf!("ERRO criando conta{}: {:?}", i + 1, e); panic!("falha ao criar conta {}: {:?}", i + 1, e); }
        };
        logf!("conta{} criada", i + 1);
        games.push(wv);
    }

    // Logins de cada conta (Twitch: nick; Kick: logada?) — usados pela grade e pelas lives
    let tw_ini: Vec<Option<(String, String)>> = games.iter().map(tw_creds).collect();
    let mut twlog: Vec<Option<String>> = tw_ini.iter().map(|x| x.as_ref().map(|c| c.0.clone())).collect();
    let mut kklog: Vec<bool> = games.iter().map(kick_logged).collect();
    logf!("logins: twitch {:?} kick {:?}", twlog, kklog);

    // Painel da grade (cartões com as estatísticas de cada conta)
    let names0: Vec<String> = (0..cfg.contas.len()).map(|i| display_name(&cfg, &[], i)).collect();
    let dash = if cfg.motor_unico {
        WebViewBuilder::new_with_web_context(&mut contexts[0]).with_additional_browser_args(args.clone()).with_browser_extensions_enabled(ext_on)
    } else {
        WebViewBuilder::new_with_web_context(&mut ui_ctx)
    }
        .with_html(DASH_HTML.replace("__NAMES__", &serde_json::to_string(&names0).unwrap()).replace("__OCULTA__", &serde_json::to_string(&cfg.grade_oculta).unwrap()).replace("__TWI__", &serde_json::to_string(&twlog).unwrap()).replace("__KKI__", &serde_json::to_string(&kklog).unwrap()))
        .with_bounds(rect(OFFSCREEN, 40, 800, 600))
        .with_ipc_handler({
            let p = proxy.clone();
            move |req| {
                let body = req.body();
                logf!("ipc painel: {}", body.chars().take(80).collect::<String>());
                if let Some(m) = parse_msg(body) { let _ = p.send_event(m); }
            }
        })
        .build_as_child(&window)
        .unwrap_or_else(|e| { logf!("ERRO criando painel: {:?}", e); panic!("painel: {:?}", e) });

    // ---- Twitch
    let mut tw: Vec<Option<twitch::TwHandle>> = (0..games.len()).map(|_| None).collect();
    let mut twl: Option<(usize, WebView)> = None;
    let mut rotom: Option<(usize, WebView)> = None; // painel da Rotom Sniper (conta, página)
    // Versão nova no GitHub? (uma consulta só, ao abrir)
    if !cfg.repo_github.trim().is_empty() {
        let (repo, up) = (cfg.repo_github.trim().to_string(), proxy.clone());
        let _ = std::thread::Builder::new().name("update".into()).stack_size(256 * 1024).spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(5));
            if let Some((tag, url)) = check_update(&repo) { let _ = up.send_event(Msg::UpdateAvail(tag, url)); }
        });
    }
    let mut update_url: Option<String> = None;
    let tw_proxy = proxy.clone();
    let start_tw = move |i: usize, login: String, token: String, cfg: &Config| -> twitch::TwHandle {
        let p = tw_proxy.clone();
        logf!("twitch conta{}: iniciando como {}", i + 1, login);
        twitch::spawn(login, token, cfg.canais.clone(), move |st| { let _ = p.send_event(Msg::TwStatus(i, st)); })
    };
    if cfg.chat_twitch {
        for (i, c) in tw_ini.into_iter().enumerate() { if let Some((login, token)) = c { tw[i] = Some(start_tw(i, login, token, &cfg)); } }
    }
    {
        let p = proxy.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if p.send_event(Msg::Tick).is_err() { break; }
        });
    }

    // ---- Discord Rich Presence
    let rpc = if cfg.discord && !cfg.discord_id.trim().is_empty() { Some(discord::spawn(cfg.discord_id.trim().to_string())) } else { None };
    let mut last_stats: Vec<Option<serde_json::Value>> = vec![None; games.len()];
    let mut baixos: Vec<Vec<String>> = vec![Vec::new(); games.len()]; // aviso de bola/poção acabando
    let mut last_presence: Option<discord::Presence> = None;
    let (mut rpc_ticks, mut rpc_rot) = (0usize, 0usize);
    let mut mem_ticks = 0usize; // medidor de RAM
    let mut livesp: Option<WebView> = None; // painel 📺 Lives
    let mut reportp: Option<WebView> = None; // painel 🐞
    let mut report_t: Option<std::time::Instant> = None; // último envio (evita mandar repetido)

    // ---- Lives com vídeo (Twitch e Kick): páginas escondidas por conta, iguais para todas
    let mut kk: Lives = (0..games.len()).map(|_| Vec::new()).collect();
    let mut lst: LiveSt = (0..games.len()).map(|_| Default::default()).collect();
    let mut kkl: Option<(usize, WebView)> = None; // tela de login da Kick
    let mut kshow: Option<usize> = None; // live trazida para a tela (👁 Ver)
    logf!("lives marcadas: {:?}", cfg.lives);
    sync_lives(&mut kk, &mut lst, &cfg, &twlog, &kklog, &mut contexts, &args, ext_on, &window, &proxy);

    let mut nicks: Vec<Option<String>> = vec![None; games.len()];
    let mut lay = Layout { active: 0, grid: false };
    apply_layout(&window, &toolbar, &dash, &games, &lay, &cfg, twl.as_ref().map(|x| &x.1).or(kkl.as_ref().map(|x| &x.1)).or(kshow.and_then(|k| kk.get(k).and_then(|v| v.first().map(|x| &x.1)))));

    let _ = toolbar.evaluate_script(&format!("window.__dmode&&window.__dmode('{}')", cfg.discord_nick));
    logf!("entrando no loop");
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let _keep = (&ui_ctx, &tw, &kk); // contextos precisam viver junto com as contas
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *control_flow = ControlFlow::Exit,
            Event::WindowEvent { event: WindowEvent::Resized(_), .. }
            | Event::WindowEvent { event: WindowEvent::ScaleFactorChanged { .. }, .. } => {
                if let Some((_, r)) = &rotom { let _ = r.set_bounds(rotom_rect(&window)); }
                if let Some(r) = &livesp { let _ = r.set_bounds(lives_rect(&window)); }
                if let Some(r) = &reportp { let _ = r.set_bounds(report_rect(&window)); }
                apply_layout(&window, &toolbar, &dash, &games, &lay, &cfg, twl.as_ref().map(|x| &x.1).or(kkl.as_ref().map(|x| &x.1)).or(kshow.and_then(|k| kk.get(k).and_then(|v| v.first().map(|x| &x.1)))));
            }
            Event::UserEvent(m) => {
                if !matches!(m, Msg::Stats(..) | Msg::Tick | Msg::TwStatus(..) | Msg::LiveStatus(..) | Msg::Mem(..) | Msg::TwLive(..) | Msg::ReportSend(..)) { logf!("evento: {:?}", m); }
                match m {
                    Msg::Tab(i) if i < games.len() => {
                        if rotom.as_ref().map_or(false, |r| r.0 != i) { rotom = None; let _ = toolbar.evaluate_script("window.__rotom&&window.__rotom(false)"); }
                        twl = None; kkl = None; if let Some(k) = kshow.take() { if let Some(w) = kk.get(k).and_then(|v| v.first().map(|x| &x.1)) { let _ = w.set_bounds(rect(OFFSCREEN, 40, 480, 270)); } }
                        lay.active = i; lay.grid = false;
                        let _ = toolbar.evaluate_script(&format!("window.__drop&&window.__drop({},false);window.__top&&window.__top({},false)", i, i));
                        let _ = dash.evaluate_script(&format!("window.__clear&&window.__clear({});window.__clearTop&&window.__clearTop({})", i, i));
                    }
                    Msg::Tab(_) => {}
                    Msg::Grid => lay.grid = !lay.grid,
                    Msg::Reload(Some(i)) => { if let Some(g) = games.get(i) { let _ = g.reload(); } }
                    Msg::Reload(None) => { for g in &games { let _ = g.reload(); } }
                    Msg::DevTools => {
                        // 🐞 = salva um diagnóstico (cópia da página) ao lado do .exe; F12 dentro do jogo abre o DevTools
                        for ws in &kk { for (_, w) in ws.iter() { let _ = w.evaluate_script("window.__hubDump&&window.__hubDump()"); } }
                        if lay.grid {
                            for g in &games { let _ = g.evaluate_script("window.__hubDump&&window.__hubDump()"); }
                        } else if let Some(g) = games.get(lay.active) {
                            let _ = g.evaluate_script("window.__hubDump&&window.__hubDump()");
                        }
                        return;
                    }
                    Msg::Rotom => {
                        if rotom.take().is_some() {
                            let _ = toolbar.evaluate_script("window.__rotom&&window.__rotom(false)");
                            if let Some(g) = games.get(lay.active) { let _ = g.focus(); }
                            return;
                        }
                        let i = lay.active.min(games.len().saturating_sub(1));
                        // A Rotom não tem popup: o clique no ícone abre o "Cockpit" (cockpit.html) numa janela própria.
                        let cockpit = base_dir().join("extensoes").join(ROTOM_ID).join("cockpit.html").is_file();
                        let Some(page) = (if cockpit { Some("cockpit.html".to_string()) } else { ext_popup(ROTOM_ID) }) else {
                            let m = std::fs::read_to_string(base_dir().join("extensoes").join(ROTOM_ID).join("manifest.json")).unwrap_or_default();
                            let resumo: String = serde_json::from_str::<serde_json::Value>(m.trim_start_matches('\u{feff}')).ok()
                                .map(|v| { let mut v = v; if let Some(o) = v.as_object_mut() { o.remove("key"); o.remove("description"); } v.to_string() })
                                .unwrap_or_else(|| "(sem manifest)".into());
                            logf!("rotom: sem pagina de popup; manifest: {}", resumo.chars().take(3000).collect::<String>());
                            let _ = toolbar.evaluate_script("window.__rotomMsg&&window.__rotomMsg()");
                            return;
                        };
                        let id = wry::browser_extension_id(ROTOM_ID).unwrap_or_else(|| ROTOM_ID.to_string());
                        let url = format!("chrome-extension://{}/{}", id, page);
                        logf!("rotom conta{}: abrindo {}", i + 1, url);
                        let b = if cfg.motor_unico {
                            WebViewBuilder::new_with_web_context(&mut contexts[0]).with_profile_name(format!("conta{}", i + 1))
                        } else {
                            WebViewBuilder::new_with_web_context(&mut contexts[i])
                        };
                        let p = proxy.clone();
                        let r = b.with_url(url)
                            .with_bounds(rotom_rect(&window))
                            .with_additional_browser_args(args.clone())
                            .with_browser_extensions_enabled(ext_on)
                            .with_devtools(true)
                            .with_initialization_script("window.addEventListener('keydown',function(e){if(!window.ipc)return;if(e.key==='Escape'||(e.ctrlKey&&(e.key==='p'||e.key==='P'))){window.ipc.postMessage('rotom');e.preventDefault();}},true);")
                            .with_ipc_handler(move |req| { if req.body() == "rotom" { let _ = p.send_event(Msg::Rotom); } })
                            .build_as_child(&window);
                        match r {
                            Ok(w) => { let _ = w.focus(); rotom = Some((i, w)); let _ = toolbar.evaluate_script("window.__rotom&&window.__rotom(true)"); }
                            Err(e) => logf!("ERRO rotom: {:?}", e),
                        }
                        return;
                    }
                    Msg::Mem(procs) => {
                        let mut donos: std::collections::HashMap<u32, String> = std::collections::HashMap::new();
                        for (i, g) in games.iter().enumerate() { if let Some(id) = g.main_frame_id() { donos.insert(id, format!("conta{} ({})", i + 1, display_name(&cfg, &nicks, i))); } }
                        for (i, v) in kk.iter().enumerate() { for (k, w) in v { if let Some(id) = w.main_frame_id() { donos.insert(id, format!("live conta{} {}", i + 1, k)); } } }
                        if let Some(id) = toolbar.main_frame_id() { donos.insert(id, "barra".into()); }
                        if let Some(id) = dash.main_frame_id() { donos.insert(id, "grade".into()); }
                        if let Some(w) = &livesp { if let Some(id) = w.main_frame_id() { donos.insert(id, "painel lives".into()); } }
                        if let Some((_, r)) = &rotom { if let Some(id) = r.main_frame_id() { donos.insert(id, "rotom".into()); } }
                        if let Some((_, r)) = &twl { if let Some(id) = r.main_frame_id() { donos.insert(id, "login twitch".into()); } }
                        if let Some((_, r)) = &kkl { if let Some(id) = r.main_frame_id() { donos.insert(id, "login kick".into()); } }
                        let (txt, csv, total, tip) = relatorio_memoria(&procs, &donos, games.len());
                        logf!("{}", txt.trim_end());
                        let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(base_dir);
                        let f = dir.join("memoria.csv");
                        let novo = !f.exists();
                        if let Ok(mut fh) = std::fs::OpenOptions::new().create(true).append(true).open(&f) {
                            use std::io::Write;
                            if novo { let _ = writeln!(fh, "minuto,total_mb,app_mb,motor_mb,conta1_mb,conta2_mb,conta3_mb,conta4_mb,lives_mb,extensoes_mb,interface_mb,outros_mb,processos,paginas_live,versao"); }
                            let _ = writeln!(fh, "{},{},{}", csv, kk.iter().map(|v| v.len()).sum::<usize>(), VERSAO);
                        }
                        let gb = format!("{:.2} GB", total as f64 / 1073741824.0).replace('.', ",");
                        let _ = toolbar.evaluate_script(&format!("window.__mem&&window.__mem({},{})",
                            serde_json::to_string(&gb).unwrap_or_default(), serde_json::to_string(&tip).unwrap_or_default()));
                        return;
                    }
                    Msg::TaskMgr => {
                        if cfg.motor_unico { pedir_memoria(&toolbar, &proxy); }
                        if let Some(g) = games.first() { if let Err(e) = g.open_task_manager() { logf!("ERRO task manager: {:?}", e); } }
                        return;
                    }
                    Msg::DiscordMode => {
                        cfg.discord_nick = match cfg.discord_nick.as_str() { "mostrar" => "borrar", "borrar" => "esconder", _ => "mostrar" }.into();
                        save_config(&cfg);
                        let _ = toolbar.evaluate_script(&format!("window.__dmode&&window.__dmode('{}')", cfg.discord_nick));
                        last_presence = None; // força reenviar
                        return;
                    }
                    Msg::OpenDevTools => {
                        if let Some(g) = games.get(lay.active) { g.open_devtools(); }
                        return;
                    }
                    Msg::Nick(i, n) => {
                        if i < nicks.len() && nicks[i].as_deref() != Some(n.as_str()) {
                            nicks[i] = Some(n);
                            push_name(&toolbar, &dash, i, &display_name(&cfg, &nicks, i));
                        }
                        return; // não precisa refazer o layout
                    }
                    Msg::TwLogin(i) if i < games.len() => {
                        logf!("twitch conta{}: abrindo login", i + 1);
                        tw[i] = None; // derruba conexão antiga, se houver
                        twlog[i] = None;
                        sync_lives(&mut kk, &mut lst, &cfg, &twlog, &kklog, &mut contexts, &args, ext_on, &window, &proxy);
                        push_lives(&dash, livesp.as_ref(), &kk, &lst);
                        // sai da Twitch neste perfil, para dar para entrar com outra conta
                        if let Ok(cs) = games[i].cookies_for_url("https://www.twitch.tv/") {
                            for c in cs.iter().filter(|c| c.domain().map_or(true, |d| d.contains("twitch.tv"))) { let _ = games[i].delete_cookie(c); }
                        }
                        let _ = dash.evaluate_script(&format!("window.__tw&&window.__tw({},null)", i));
                        let b = if cfg.motor_unico {
                            WebViewBuilder::new_with_web_context(&mut contexts[0]).with_profile_name(format!("conta{}", i + 1))
                        } else {
                            WebViewBuilder::new_with_web_context(&mut contexts[i])
                        };
                        match b.with_url("https://www.twitch.tv/login").with_additional_browser_args(args.clone()).with_browser_extensions_enabled(ext_on).build_as_child(&window) {
                            Ok(w) => twl = Some((i, w)),
                            Err(e) => logf!("ERRO login twitch: {:?}", e),
                        }
                    }
                    Msg::TwLogin(_) => {}
                    Msg::TwCancel => { twl = None; kkl = None; if let Some(k) = kshow.take() { if let Some(w) = kk.get(k).and_then(|v| v.first().map(|x| &x.1)) { let _ = w.set_bounds(rect(OFFSCREEN, 40, 480, 270)); } } }
                    Msg::LiveShow(i) => {
                        if let Some(v) = kk.get_mut(i) {
                            // mostra de preferência uma que já está tocando
                            if let Some(j) = v.iter().position(|(k, _)| lst[i].get(k).and_then(|x| x.get("st")).and_then(|x| x.as_str()) == Some("ok")) { v.swap(0, j); }
                            if !v.is_empty() { twl = None; kkl = None; livesp = None; let _ = toolbar.evaluate_script("window.__livesp&&window.__livesp(false)"); kshow = Some(i); }
                        }
                    }
                    Msg::LiveStatus(i, k, v) => {
                        if let Some(m) = lst.get_mut(i) {
                            if kk[i].iter().any(|(x, _)| x == &k) {
                                let antes = m.get(&k).and_then(|x| x.get("st")).and_then(|x| x.as_str()).unwrap_or("").to_string();
                                let agora = v.get("st").and_then(|x| x.as_str()).unwrap_or("").to_string();
                                if antes != agora { logf!("live conta{} {}: {} {}", i + 1, k, agora, v.get("q").and_then(|x| x.as_str()).unwrap_or("")); }
                                m.insert(k, v);
                            }
                        }
                        push_lives(&dash, livesp.as_ref(), &kk, &lst);
                        return;
                    }
                    Msg::ReportPanel => {
                        if reportp.take().is_some() { return; }
                        let b = if cfg.motor_unico {
                            WebViewBuilder::new_with_web_context(&mut contexts[0]).with_additional_browser_args(args.clone()).with_browser_extensions_enabled(ext_on)
                        } else {
                            WebViewBuilder::new_with_web_context(&mut ui_ctx)
                        };
                        let p = proxy.clone();
                        match b.with_html(REPORT_HTML).with_bounds(report_rect(&window))
                            .with_ipc_handler(move |req| { if let Some(m) = parse_msg(req.body()) { let _ = p.send_event(m); } })
                            .build_as_child(&window) {
                            Ok(w) => { let _ = w.focus(); reportp = Some(w); }
                            Err(e) => logf!("ERRO painel relatorio: {:?}", e),
                        }
                        return;
                    }
                    Msg::ReportSend(texto) => {
                        if report_t.map_or(false, |t| t.elapsed().as_secs() < 60) {
                            if let Some(w) = &reportp { let _ = w.evaluate_script("window.__done&&window.__done(false,'Espere 1 minuto para mandar outro.')"); }
                            return;
                        }
                        report_t = Some(std::time::Instant::now());
                        // pede uma medição de RAM nova para ir junto
                        if cfg.motor_unico { pedir_memoria(&toolbar, &proxy); }
                        let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(base_dir);
                        let nicks_txt: Vec<String> = (0..games.len()).map(|i| display_name(&cfg, &nicks, i)).collect();
                        let paginas: usize = kk.iter().map(|v| v.len()).sum();
                        let resumo = format!(
                            "PokeIdle Hub v{}\nWindows: {} {}\nContas: {} ({})\nTwitch: {:?}\nKick: {:?}\nLives marcadas: {:?} ({} páginas abertas)\nAberto há: {} min\nmotor_unico={} pausar_desenho={} extensões={}\n\nMensagem:\n{}\n",
                            VERSAO, std::env::consts::OS, std::env::consts::ARCH, games.len(), nicks_txt.join(", "),
                            twlog, kklog, cfg.lives, paginas, T0.get().map(|t| t.elapsed().as_secs() / 60).unwrap_or(0),
                            cfg.motor_unico, cfg.pausar_desenho, ext_on, texto.trim());
                        logf!("relatorio: enviando ({} caracteres de mensagem)", texto.len());
                        let titulo = format!("🐞 **Relatório** · v{} · {} · {}\n{}", VERSAO, nicks_txt.first().cloned().unwrap_or_default(),
                            if cfg.lives.is_empty() { "sem lives".to_string() } else { format!("{} lives / {} páginas", cfg.lives.len(), paginas) },
                            if texto.trim().is_empty() { "(sem mensagem)".to_string() } else { format!("> {}", texto.trim().replace('\n', "\n> ")) });
                        let p = proxy.clone();
                        let _ = std::thread::Builder::new().name("relatorio".into()).spawn(move || {
                            std::thread::sleep(std::time::Duration::from_secs(2)); // dá tempo da medição de RAM entrar no log
                            let log = ultimos_bytes(&dir.join("log.txt"), 600 * 1024);
                            let mem = ultimos_bytes(&dir.join("memoria.csv"), 200 * 1024);
                            let r = match RELATORIO_URL {
                                Some(u) => enviar_relatorio(u, &titulo, &[("resumo.txt", resumo.clone().into_bytes()), ("log.txt", log), ("memoria.csv", mem)]),
                                None => {
                                    let f = dir.join("relatorio.txt");
                                    let mut t = resumo.into_bytes(); t.extend(b"\n----- log.txt -----\n"); t.extend(log);
                                    std::fs::write(&f, t).map_err(|e| e.to_string()).and(Err("Esta versão não envia sozinha: mande o arquivo relatorio.txt (na pasta do app) para o desenvolvedor.".into()))
                                }
                            };
                            let _ = p.send_event(match r { Ok(()) => Msg::ReportDone(true, "✓ Enviado! Valeu, o desenvolvedor já recebeu.".into()), Err(e) => Msg::ReportDone(false, format!("Não deu para enviar: {e}")) });
                        });
                        return;
                    }
                    Msg::ReportDone(ok, msg) => {
                        logf!("relatorio: {}", msg);
                        if !ok { report_t = None; }
                        if let Some(w) = &reportp { let _ = w.evaluate_script(&format!("window.__done&&window.__done({},{})", ok, serde_json::to_string(&msg).unwrap())); }
                        return;
                    }
                    Msg::GradeOculta(v) => {
                        cfg.grade_oculta = v.into_iter().map(|x| x.chars().take(60).collect()).take(80).collect();
                        logf!("grade: escondido {:?}", cfg.grade_oculta);
                        save_config(&cfg);
                        return;
                    }
                    Msg::Acao(i, a) => {
                        if let Some(g) = games.get(i) {
                            logf!("conta{}: ação {}", i + 1, a);
                            let _ = g.evaluate_script(&format!("window.__hubAcao&&window.__hubAcao({})", serde_json::to_string(&a).unwrap()));
                        }
                        return;
                    }
                    Msg::AcaoRes(i, v) => {
                        logf!("conta{}: resultado {}", i + 1, v);
                        let _ = dash.evaluate_script(&format!("window.__acao&&window.__acao({},{})", i, v));
                        return;
                    }
                    Msg::SetLives(v) => {
                        let mut novo: Vec<String> = Vec::new();
                        for k in v { if let Some((p, c)) = live_parts(&k) { let k = format!("{p}:{c}"); if !novo.contains(&k) { novo.push(k); } } }
                        logf!("lives marcadas: {:?}", novo);
                        cfg.lives = novo;
                        save_config(&cfg);
                        if let Some(k) = kshow.take() { if let Some(w) = kk.get(k).and_then(|v| v.first().map(|x| &x.1)) { let _ = w.set_bounds(rect(OFFSCREEN, 40, 480, 270)); } }
                        sync_lives(&mut kk, &mut lst, &cfg, &twlog, &kklog, &mut contexts, &args, ext_on, &window, &proxy);
                        push_lives(&dash, livesp.as_ref(), &kk, &lst);
                        return;
                    }
                    Msg::LivesPanel => {
                        if livesp.take().is_some() { let _ = toolbar.evaluate_script("window.__livesp&&window.__livesp(false)"); return; }
                        let data = serde_json::json!({
                            "twitch": cfg.canais, "kick": cfg.kick_canais, "sel": cfg.lives,
                            "ntw": twlog.iter().filter(|x| x.is_some()).count(), "nkk": kklog.iter().filter(|x| **x).count(),
                        });
                        let b = if cfg.motor_unico {
                            WebViewBuilder::new_with_web_context(&mut contexts[0]).with_additional_browser_args(args.clone()).with_browser_extensions_enabled(ext_on)
                        } else {
                            WebViewBuilder::new_with_web_context(&mut ui_ctx)
                        };
                        let p = proxy.clone();
                        let r = b.with_html(LIVES_HTML.replace("__DATA__", &data.to_string()))
                            .with_bounds(lives_rect(&window))
                            .with_ipc_handler(move |req| { if let Some(m) = parse_msg(req.body()) { let _ = p.send_event(m); } })
                            .build_as_child(&window);
                        match r {
                            Ok(w) => {
                                let _ = w.focus();
                                livesp = Some(w);
                                let _ = toolbar.evaluate_script("window.__livesp&&window.__livesp(true)");
                                push_lives(&dash, livesp.as_ref(), &kk, &lst);
                                let (canais, p) = (cfg.canais.clone(), proxy.clone());
                                let _ = std::thread::Builder::new().name("aovivo".into()).stack_size(256 * 1024).spawn(move || {
                                    if let Some(l) = twitch_ao_vivo(&canais) { let _ = p.send_event(Msg::TwLive(l)); }
                                });
                            }
                            Err(e) => logf!("ERRO painel lives: {:?}", e),
                        }
                        return;
                    }
                    Msg::TwLive(l) => {
                        if let Some(w) = &livesp { let _ = w.evaluate_script(&format!("window.__aovivo&&window.__aovivo('twitch',{})", serde_json::to_string(&l).unwrap())); }
                        return;
                    }
                    Msg::KickLogin(i) if KICK && i < games.len() => {
                        logf!("kick conta{}: abrindo login", i + 1);
                        kklog[i] = false;
                        let _ = dash.evaluate_script(&format!("window.__kk&&window.__kk({},false)", i));
                        sync_lives(&mut kk, &mut lst, &cfg, &twlog, &kklog, &mut contexts, &args, ext_on, &window, &proxy);
                        push_lives(&dash, livesp.as_ref(), &kk, &lst);
                        let b = if cfg.motor_unico {
                            WebViewBuilder::new_with_web_context(&mut contexts[0]).with_profile_name(format!("conta{}", i + 1))
                        } else {
                            WebViewBuilder::new_with_web_context(&mut contexts[i])
                        };
                        match b.with_url("https://kick.com/").with_additional_browser_args(args.clone()).with_browser_extensions_enabled(ext_on).build_as_child(&window) {
                            Ok(w) => { twl = None; kkl = Some((i, w)); }
                            Err(e) => logf!("ERRO login kick: {:?}", e),
                        }
                    }
                    Msg::KickLogin(_) => {}
                    Msg::Tick => {
                        mem_ticks += 1; // Tick = 2 s
                        if cfg.motor_unico && (mem_ticks == 30 || (mem_ticks > 30 && (mem_ticks - 30) % 150 == 0)) { pedir_memoria(&toolbar, &proxy); }
                        if livesp.is_some() && mem_ticks % 60 == 0 {
                            let (canais, p) = (cfg.canais.clone(), proxy.clone());
                            let _ = std::thread::Builder::new().name("aovivo".into()).stack_size(256 * 1024).spawn(move || {
                                if let Some(l) = twitch_ao_vivo(&canais) { let _ = p.send_event(Msg::TwLive(l)); }
                            });
                        }
                        if let Some(tx) = &rpc {
                            rpc_ticks += 1;
                            let passo = (cfg.discord_intervalo.max(10) / 2) as usize; // Tick = 2 s
                            if rpc_ticks % passo == 0 { rpc_rot += 1; }
                            let names: Vec<String> = (0..games.len()).map(|k| display_name(&cfg, &nicks, k)).collect();
                            let p = presence_from(&last_stats, &names, &cfg.discord_nick, rpc_rot, &cfg.discord_emoji);
                            let quase_igual = match (&p, &last_presence) {
                                (Some(a), Some(b)) => {
                                    let perto = match (a.start, b.start) { (Some(x), Some(y)) => x.abs_diff(y) < 90, (None, None) => true, _ => false };
                                    perto && a.details == b.details && a.state == b.state && a.large_image == b.large_image && a.large_text == b.large_text
                                }
                                _ => false,
                            };
                            if p != last_presence && !quase_igual { let _ = tx.send(p.clone()); last_presence = p; }
                        }
                        // login da Kick: quando aparecer a sessão, fecha a tela e abre a live escondida
                        let kick_ok = kkl.as_ref().and_then(|(i, w)| if kick_logged(w) { Some(*i) } else { None });
                        if let Some(i) = kick_ok {
                            kkl = None;
                            logf!("kick conta{}: logada", i + 1);
                            kklog[i] = true;
                            let _ = dash.evaluate_script(&format!("window.__kk&&window.__kk({},true)", i));
                            sync_lives(&mut kk, &mut lst, &cfg, &twlog, &kklog, &mut contexts, &args, ext_on, &window, &proxy);
                            push_lives(&dash, livesp.as_ref(), &kk, &lst);
                            apply_layout(&window, &toolbar, &dash, &games, &lay, &cfg, None);
                            return;
                        }
                        // enquanto a tela de login está aberta, espera o login aparecer nos cookies
                        let found = twl.as_ref().and_then(|(i, w)| tw_creds(w).map(|c| (*i, c)));
                        match found {
                            Some((i, (login, token))) => {
                                twl = None; // fecha e libera a memória da tela de login
                                logf!("twitch conta{}: logada como {}", i + 1, login);
                                let _ = dash.evaluate_script(&format!("window.__tw&&window.__tw({},{})", i, serde_json::to_string(&login).unwrap()));
                                twlog[i] = Some(login.clone());
                                if cfg.chat_twitch { tw[i] = Some(start_tw(i, login, token, &cfg)); }
                                sync_lives(&mut kk, &mut lst, &cfg, &twlog, &kklog, &mut contexts, &args, ext_on, &window, &proxy);
                                push_lives(&dash, livesp.as_ref(), &kk, &lst);
                            }
                            None => return,
                        }
                    }
                    Msg::TwStatus(i, st) => {
                        if st.contains("\"auth\"") || st.contains("\"caiu\"") { logf!("twitch conta{}: {}", i + 1, st); }
                        return;
                    }
                    Msg::Kick(i, on) => {
                        let _ = toolbar.evaluate_script(&format!("window.__kick&&window.__kick({},{})", i, on));
                        if on {
                            logf!("conta{}: aviso de conta aberta em outro lugar", i + 1);
                            window.request_user_attention(Some(tao::window::UserAttentionType::Critical));
                        }
                        return;
                    }
                    Msg::Top(i) => {
                        let _ = toolbar.evaluate_script(&format!("window.__top&&window.__top({},true)", i));
                        window.request_user_attention(Some(tao::window::UserAttentionType::Informational));
                        return;
                    }
                    Msg::Drop(i) => {
                        let _ = toolbar.evaluate_script(&format!("window.__drop&&window.__drop({},true)", i));
                        window.request_user_attention(Some(tao::window::UserAttentionType::Informational));
                        return;
                    }
                    Msg::Stats(i, j) => {
                        if let (Some(slot), Ok(mut v)) = (last_stats.get_mut(i), serde_json::from_str::<serde_json::Value>(&j)) {
                            // o jogo às vezes redesenha no meio da leitura: mantém o último valor bom de cada campo
                            if let (Some(old), Some(obj)) = (slot.as_ref(), v.as_object_mut()) {
                                for k in ["stats", "pl", "pk", "hunt", "timer", "bonus", "rare", "best", "items", "prev", "uso"] {
                                    let vazio = match obj.get(k) { None | Some(serde_json::Value::Null) => true, Some(serde_json::Value::String(x)) => x.is_empty(), Some(serde_json::Value::Array(a)) => a.is_empty(), _ => false };
                                    if vazio { if let Some(o) = old.get(k) { obj.insert(k.into(), o.clone()); } }
                                }
                            }
                            // bola/poção do automático acabando? (avisa na aba, na grade e piscando a barra de tarefas)
                            let low = itens_baixos(&v, cfg.alerta_bola, cfg.alerta_pocao);
                            if let Some(prev) = baixos.get_mut(i) {
                                let novo = low.iter().any(|x| !prev.iter().any(|p| p.split(' ').next() == x.split(' ').next()));
                                if &low != prev {
                                    let txt = serde_json::to_string(&low.join(" · ")).unwrap();
                                    let _ = toolbar.evaluate_script(&format!("window.__low&&window.__low({},{})", i, txt));
                                    let _ = dash.evaluate_script(&format!("window.__low&&window.__low({},{})", i, serde_json::to_string(&low).unwrap()));
                                    if novo { logf!("conta{}: acabando {:?}", i + 1, low); window.request_user_attention(Some(tao::window::UserAttentionType::Informational)); }
                                    *prev = low;
                                }
                            }
                            *slot = Some(v);
                        }
                        let _ = dash.evaluate_script(&format!("window.__upd&&window.__upd({},{})", i, j));
                        return;
                    }
                    Msg::Rename(i, n) => {
                        if i < cfg.contas.len() {
                            cfg.contas[i] = if n.is_empty() { default_name(i) } else { n };
                            save_config(&cfg);
                            push_name(&toolbar, &dash, i, &display_name(&cfg, &nicks, i));
                        }
                        return;
                    }
                    Msg::UpdateAvail(tag, url) => {
                        let _ = toolbar.evaluate_script(&format!("window.__update&&window.__update({})", serde_json::to_string(&tag).unwrap()));
                        update_url = Some(url);
                        return;
                    }
                    Msg::OpenUpdate => {
                        if let Some(u) = &update_url { let _ = std::process::Command::new("explorer").arg(u).spawn(); }
                        return;
                    }
                    Msg::Insta => {
                        // abre no navegador padrão da pessoa (não dentro do app)
                        let _ = std::process::Command::new("explorer").arg(format!("https://www.instagram.com/{INSTA}/")).spawn();
                        return;
                    }
                    Msg::OpenConfig => { let _ = std::process::Command::new("explorer").arg(base_dir()).spawn(); }
                }
                apply_layout(&window, &toolbar, &dash, &games, &lay, &cfg, twl.as_ref().map(|x| &x.1).or(kkl.as_ref().map(|x| &x.1)).or(kshow.and_then(|k| kk.get(k).and_then(|v| v.first().map(|x| &x.1)))));
            }
            _ => {}
        }
    });
}
