<div align="center">

# 🎮 PokeIdle Hub

**Suas contas do PokéIdle numa janela só — leve, sempre ligadas e com as lives da Twitch e da Kick rodando escondidas.**

[![Download](https://img.shields.io/github/v/release/sourafaelads/pokeidle?label=baixar&style=for-the-badge&color=7b4fd6)](https://github.com/sourafaelads/pokeidle/releases/latest)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?style=for-the-badge&logo=windows&logoColor=white)
![Rust](https://img.shields.io/badge/feito%20em-Rust-000000?style=for-the-badge&logo=rust&logoColor=white)
![Licença MIT](https://img.shields.io/badge/licen%C3%A7a-MIT-f5c542?style=for-the-badge)

<img src="docs/painel.png" alt="Painel em grade com 4 contas" width="100%">

[⬇️ Baixar](#%EF%B8%8F-como-baixar-e-instalar) · [🚀 Primeiro uso](#-primeiro-uso) · [📺 Lives e bônus](#-como-funcionam-os-bônus) · [❓ Dúvidas](#-dúvidas-frequentes) · [🐞 Bugs e ideias](#-bugs-e-ideias)

</div>

---

## ✨ O que ele faz

Quem joga com várias contas sabe: 4 abas do jogo + 7 lives da Twitch abertas no navegador = PC pesado, abas que congelam e live que cai no meio da noite. O **PokeIdle Hub** resolve isso:

| | |
|---|---|
| 🪟 **Até 4 contas numa janela** | O máximo permitido pelas regras do jogo. Cada conta com o próprio login, fora do seu navegador do dia a dia. O nome da aba vira o nick da conta. |
| 🪶 **Leve de verdade** | Feito em Rust, com o motor do Edge que já vem no Windows. Usa uma fração da RAM de um navegador com tudo aberto. |
| 💤 **Nunca congela** | As contas continuam rodando mesmo minimizadas ou fora da tela. Dá para deixar a noite toda. |
| 📺 **Lives da Twitch e da Kick escondidas** | Você marca no painel **📺 Lives** quais streamers quer assistir (nenhum, um ou todos). Cada conta conectada assiste as marcadas **sem som, na menor qualidade e fora da tela**, e o app volta pra live sozinho se ela cair ou tiver raid. |
| ▦ **Painel em grade** | As 4 contas lado a lado: XP/h, lucro/h, abates, capturas, "upa em X min", bônus ativos, melhor captura, itens e drops raros. Números grandes se ajustam ao bloco (viram *99,2 mi*) quando a janela é pequena. |
| ✏️ **Grade do seu jeito** | No **✏️ Personalizar**, clique no ✕ do que não quer ver (capturas, barras, cada número, imagens…). Tem o atalho **⚡ Ultra leve**, que deixa só os números. |
| 💰 **Reset e Vender depot** | Botões em cada cartão: zeram a sessão ou vendem todo o Depot daquela conta sem abrir o jogo (2 cliques, com a confirmação do próprio jogo). |
| 🎯 **Extensões** | Carrega a **/hunt for PokeIdle**, a **Rotom Sniper** (Cockpit no botão 🎯 ou `Ctrl+P`) e a **Smart Market**. |
| 📊 **Medidor de RAM** | Mostra na barra quanto o app está usando, separado por conta, lives e extensões, e guarda o histórico em `memoria.csv`. |
| 🎮 **Discord** | Mostra no seu perfil o Pokémon em campo, nível, onde está caçando e o tempo de sessão. |
| 🔔 **Avisos sem abrir a grade** | Pokébola ou poção do automático acabando (🎒 na aba + a barra de tarefas pisca), drop raro novo (★), conta derrubada (⚠), conta repetida e versão nova do app. |
| 🏆 **Capturas** | Melhor captura com horário, **nota na evolução final** (verde quando passa de 3,5 — o mínimo do Mercado), IV de cada stat com 28+ em destaque e a *última melhor* logo abaixo. Recorde novo 3,5+ avisa na aba (🏆). ✨ Shiny vistos e pegos em destaque. |

---

## 🪶 Feito para PC fraco

Esse é o objetivo número 1 do projeto: **rodar as 4 contas num PC simples sem travar o resto**. Por isso ele é feito em Rust (sem Electron, sem Chrome embutido) e usa o motor do Edge que já vem no Windows, com um único motor dividido entre todas as contas.

### Antes × depois (medido no PC do autor)

Medido no Gerenciador de Tarefas, num PC com 14 GB de RAM (v0.43, com a Twitch ainda pelo chat).

| | Navegador (Brave) | **PokeIdle Hub** |
|---|---|---|
| **RAM** (4 contas + 7 lives) | ~5,7 GB | **~0,9 a 1 GB** |
| **CPU** | 100% da referência | **~93% a menos** |
| **Abas congelando / live caindo de madrugada** | sim | **não** (o app reconecta sozinho) |

> [!IMPORTANT]
> **Desde a v0.50 o bônus exige a live com vídeo de verdade** (só o chat não conta mais). Por isso as lives agora são opcionais: o app abre **só as que você marcar**, e cada uma pesa uns **300–500 MB por conta conectada**. Sem nenhuma marcada, o app fica no ~1 GB das 4 contas. O **📊** na barra mostra o valor real no seu PC.

**Por que fica tão leve**

- **Live só quando você quer:** nada abre sozinho. As marcadas rodam sem som, na menor qualidade e fora da tela.
- **Live offline "dorme":** troca por uma página de texto minúscula e só volta quando o streamer entra. A live também perde os anúncios e extensões (cada um abria um processo) e recarrega a cada 2 h para não inchar.
- **Um motor só:** as 4 contas dividem o mesmo motor (cada uma com o próprio login), em vez de 4 navegadores.
- **Conta fora da vista não desenha:** o jogo continua rodando, mas sem gastar CPU/GPU pintando a tela.
- **Grade leve:** o painel lê só os números do jogo, em vez de mostrar 4 jogos encolhidos.

### Quanto pesa cada escolha

| Lives marcadas | Páginas com vídeo (4 contas conectadas) | PC fraco |
|---|---|---|
| Nenhuma | 0 | ✅ ideal |
| 1 da Twitch | 4 | ✅ costuma ir bem |
| 1 da Twitch + 1 da Kick | 8 | ⚠️ só se sobrar memória |
| Várias | 4 por live | ❌ só PC forte |

> Desde a v0.50 é **um programa só** com Twitch e Kick. Não existe mais o `PokeIdleHub-Kick.exe`.

---

## ⬇️ Como baixar e instalar

1. Vá em **[Releases](https://github.com/sourafaelads/pokeidle/releases/latest)** e baixe o arquivo **`.zip`** da versão mais nova.
2. **Extraia** o zip numa pasta (ex.: `Documentos\PokeIdle Hub`). Não rode de dentro do zip.
3. Abra o **`PokeIdleHub.exe`**.

> [!NOTE]
> **O Windows avisou "O Windows protegeu o computador"?** É normal em programas novos que ainda não têm assinatura paga. Clique em **Mais informações → Executar assim mesmo**. O código está todo aqui no repositório para quem quiser conferir.

**O que vem no zip**

| Arquivo | Para que serve |
|---|---|
| `PokeIdleHub.exe` | O app (Twitch e Kick no mesmo programa) |
| `WebView2Loader.dll` | Precisa ficar **na mesma pasta** do .exe |
| `LEIA-ME.txt` | Guia rápido |

> [!TIP]
> **Vindo de uma versão antiga?** Feche o app, substitua o `PokeIdleHub.exe` e apague o `PokeIdleHub-Kick.exe` se tiver. Os logins continuam salvos.

**Requisitos:** Windows 10 ou 11 (o motor WebView2 já vem instalado; se faltar, o Windows baixa sozinho pelo Edge).

---

## 🚀 Primeiro uso

1. **Faça login em cada aba** (1 a 4). Espere o ✓ da Cloudflare aparecer antes de clicar em *Entrar*.
   Cada aba precisa de uma **conta diferente** — se duas abas usarem a mesma conta, uma derruba a outra.
2. Abra a **▦ Grade** e, em cada cartão, clique em **Conectar** na Twitch e/ou na Kick e entre com a conta **vinculada àquela conta do jogo** (veja abaixo).
3. Clique em **📺 Lives** na barra e marque quais streamers quer assistir. Vem tudo desmarcado.
4. Pronto. Da próxima vez, tudo abre e conecta sozinho — os logins ficam salvos no seu PC.

---

## 💜 Como funcionam os bônus

### Lives da Twitch e da Kick

O PokéIdle dá **% a mais de XP** para quem está assistindo às lives parceiras. Hoje o jogo só conta quem está com **o vídeo rodando de verdade**.

O PokeIdle Hub abre essas lives **escondidas, sem som e na menor qualidade**, com a Twitch/Kick de cada conta, e só as que você marcar no painel **📺 Lives**:

- O que você marca vale para **todas as contas conectadas** naquela plataforma.
- O painel mostra quem está **● ao vivo** na Twitch e, nas marcadas, quantas contas estão assistindo (ex.: *assistindo 4/4*).
- Live offline fica esperando e entra sozinha quando o streamer começar. Se tiver raid, o app volta pro canal.
- No cartão da Grade, **👁 Ver** traz a live para a tela (para resgatar pontos, por exemplo). Feche no **✕** lá em cima.

```
 Conta do jogo  ──vinculada no jogo──▶  Twitch / Kick  ──o app assiste escondido──▶  lives marcadas
     (phl...)                              (sua conta)                                 💜 +% XP
```

**Para o bônus contar, a regra é uma só:**

> A conta da Twitch/Kick que você conecta no cartão da Grade tem que ser **a mesma que está vinculada àquela conta dentro do jogo**.

| Situação | Resultado |
|---|---|
| Conta 1 vinculada à Twitch *A* e o app conectado com *A* | ✅ Bônus Twitch ativo |
| Conta 1 vinculada à Twitch *A* e o app conectado com *B* | ❌ "Twitch ao vivo · assista" (sem bônus) |
| Duas contas usando a mesma Twitch | ⚠️ Só uma recebe o bônus |

- Onde ver o vínculo: dentro do jogo, na área de bônus da Twitch aparece **"Conta vinculada: …"**.
- Para trocar: no cartão da conta na Grade, clique em **Trocar**.
- O jogo leva **alguns minutos** para reconhecer. Quando reconhecer, aparece o chip do bônus no cartão.
- A Kick se vincula dentro do jogo em *Bônus na Kick*.

### VIP, Boost de Guild e outros

Esses são do próprio jogo. O app só **mostra** quais estão ativos e quanto tempo falta, no cartão de cada conta.

---

## 🧭 A barra de cima

| Botão | O que faz |
|---|---|
| **1 · 2 · 3 · 4** | Troca de conta. Duplo clique renomeia. **↻** recarrega só aquela conta. |
| **▦ Grade** | Painel com todas as contas lado a lado. Clique num cartão para abrir a conta. Em cada cartão: **↺ Reset** (zera a sessão) e **💰 Vender depot**. No canto, **✏️ Personalizar** esconde o que você não usa. |
| **📺 Lives** | Escolhe quais lives da Twitch e da Kick ficam ligadas. |
| **🎯 Rotom** | Abre o Cockpit da Rotom Sniper da conta aberta. |
| **↻ Todas** | Recarrega todas as contas. |
| **Discord: …** | Como seu nick aparece no Discord: *mostrar*, *borrar* ou *esconder*. |
| **📊 x,xx GB** | RAM total do app. Passe o mouse para ver por conta, lives e extensões; clique para o gerenciador do motor. |
| **🐞** | Manda um relatório para o desenvolvedor em 1 clique (o registro do app e o uso de RAM — sem senha nem login). |
| **⚙** | Abre a pasta de configuração. |

### ⌨️ Atalhos

| Atalho | Ação |
|---|---|
| `Ctrl` + `1`…`4` | Trocar de conta |
| `Ctrl` + `G` | Grade |
| `Ctrl` + `P` | Rotom Sniper |
| `F12` | Ferramentas de desenvolvedor |

---

## 🧩 Extensões (/hunt, Rotom Sniper e Smart Market)

O app usa as extensões que **já estão instaladas** no seu Brave, Chrome ou Edge:

1. Instale no seu navegador: [/hunt for PokeIdle](https://chromewebstore.google.com/detail/mhnplloljgchpfpcpbhmcokmnefodjnh), [Rotom Sniper](https://chromewebstore.google.com/detail/olccbpdjdkbfgondiiaicmlifhbcggmk) e [Smart Market](https://chromewebstore.google.com/detail/lhfeijlnlbglakplddjgbaopgcdfkcmm).
2. Feche e abra o PokeIdle Hub. Ele copia e carrega nas 4 contas.

Quando a extensão atualizar no navegador, o app pega a versão nova na próxima vez que abrir.

---

## 🎮 Discord

Com o Discord aberto no PC, aparece no seu perfil **"Jogando Idle Hub"** com:
- o **seu Pokémon em campo** (sprite animado), nick e nível;
- onde está caçando e contra quem;
- o **tempo da sessão**.

Com várias contas, ele alterna entre elas a cada minuto. Não quer mostrar o nick? Clique em **Discord:** na barra até ficar *borrar* ou *esconder*.

---

## ⚙️ Configurações (`config.json`)

Clique em **⚙** para abrir a pasta. **Feche o app antes de editar.**

| Opção | Padrão | O que faz |
|---|---|---|
| `contas` | `["Conta 1", …]` | Nomes das abas (com "Conta N", usa o nick do jogo) |
| `lives` | `[]` | Lives ligadas (`"twitch:canal"` / `"kick:canal"`). Mais fácil pelo botão **📺 Lives** |
| `canais` | lives parceiras | Canais da Twitch que aparecem no painel (os padrão são somados sozinhos) |
| `kick_canais` | lives parceiras | O mesmo para a Kick |
| `chat_twitch` | `false` | Entrar também no chat da Twitch (modo antigo, sem vídeo) |
| `discord` | `true` | Mostrar no Discord |
| `discord_nick` | `"mostrar"` | `"mostrar"`, `"borrar"` ou `"esconder"` |
| `discord_emoji` | `"🧢"` | Emoji antes do nick (`""` = nenhum) |
| `discord_intervalo` | `60` | Segundos para alternar de conta no Discord |
| `pausar_desenho` | `true` | Contas fora da vista não desenham (menos CPU) |
| `memoria_baixa` | `false` | Enxuga a memória das contas fora da vista |
| `mostrar_insta` | `true` | Botão do Instagram do autor na barra |
| `repo_github` | `sourafaelads/pokeidle` | Onde procurar versão nova (`""` = não procurar) |
| `grade_oculta` | `[]` | Partes da grade escondidas (mais fácil pelo **✏️ Personalizar**) |
| `alerta_bola` | `10000` | Avisa quando as pokébolas marcadas no automático somarem menos que isso (`0` = desligado) |
| `alerta_pocao` | `10000` | O mesmo para as poções do automático |

---

## 🔒 Seus dados

- **A senha não é salva.** O app guarda só a sessão (cookies), igual a um navegador, em `%LOCALAPPDATA%\PokeIdleHub\`.
- **Não compartilhe essa pasta** — quem tiver ela entra logado nas suas contas.
- Para passar o app para um amigo, mande só o **zip da Release** (ou o .exe + .dll).
- O app não envia nada para servidor nenhum. Ele só fala com o jogo, a Twitch, a Kick, o Discord do seu PC e, ao abrir, olha se há versão nova aqui no GitHub.

---

## ❓ Dúvidas frequentes

<details>
<summary><b>O bônus da Twitch não aparece numa conta</b></summary>

Confira três coisas: (1) a live está marcada no **📺 Lives** e aparece com ✓ no cartão; (2) a Twitch conectada no cartão é **a mesma vinculada no jogo** (senão, **Trocar**); (3) duas contas do jogo não usam a mesma Twitch. Depois espere alguns minutos.
</details>

<details>
<summary><b>O app ficou pesado depois que marquei lives</b></summary>

Cada live marcada abre uma página com vídeo **por conta conectada** (4 contas = 4 páginas). Passe o mouse no **📊** da barra para ver quanto cada parte gasta e desmarque as que não precisa.
</details>

<details>
<summary><b>Aparece "Conta aberta em outro lugar"</b></summary>

A mesma conta do jogo está logada em duas abas (ou no app e no navegador ao mesmo tempo). Deixe cada conta em um lugar só. O cartão da Grade avisa quando duas abas estão com a mesma conta.
</details>

<details>
<summary><b>Ficou preso na tela da Cloudflare</b></summary>

Espere o ✓ aparecer sozinho antes de clicar em qualquer coisa. Se travar, clique no **↻** da aba.
</details>

<details>
<summary><b>Quero deixar ligado a noite toda</b></summary>

No Windows: **Configurações → Sistema → Energia → Suspender quando conectado: Nunca**. O app continua rodando com a tela desligada.
</details>

<details>
<summary><b>A extensão não aparece</b></summary>

Ela precisa estar instalada no Brave, Chrome ou Edge. Instale, feche e abra o app de novo.
</details>

<details>
<summary><b>Como fico sabendo de versão nova?</b></summary>

Ao abrir, o app consulta este repositório. Se tiver versão nova, aparece o botão verde **⬆ Nova versão** na barra. Também dá para clicar em **Watch → Custom → Releases** aqui no GitHub para receber e-mail.
</details>

---

## 🛠️ Compilar a partir do código

Precisa do [Rust](https://rustup.rs) no Windows.

```bash
git clone https://github.com/sourafaelads/pokeidle
cd pokeidle
cargo build --release
```

O executável sai em `target\release\pokeidle-hub.exe`. Copie o `WebView2Loader.dll` da Release para a mesma pasta.

> O envio da 🐞 só funciona na versão oficial (o endereço de destino entra na hora de compilar, pela variável `HUB_RELATORIO_URL`). Sem ela, a 🐞 salva um `relatorio.txt` na pasta do app.

**Estrutura**

```
src/main.rs      janela, abas, grade, lives, extensões, medidor e atalhos
src/twitch.rs    chat da Twitch (modo antigo, opcional)
src/discord.rs   Rich Presence pelo IPC local do Discord
vendor/wry/      wry 0.53 com pequenos ajustes para o WebView2
                 (perfis por conta, extensões, memória, gerenciador de tarefas)
```

Quer mandar código? Leia o [guia de contribuição](CONTRIBUTING.md).

---

## 🐞 Bugs e ideias

**Achou um problema?** O jeito mais fácil: clique na **🐞** dentro do app, escreva o que aconteceu e clique em **Enviar relatório**. Pronto, chega direto pra mim.

Prefere o GitHub ou tem uma ideia? Abra uma issue:

<div align="center">

[![Reportar bug](https://img.shields.io/badge/🐞_Reportar_bug-d73a49?style=for-the-badge)](https://github.com/sourafaelads/pokeidle/issues/new?template=bug.yml)
[![Sugerir ideia](https://img.shields.io/badge/💡_Sugerir_ideia-7b4fd6?style=for-the-badge)](https://github.com/sourafaelads/pokeidle/issues/new?template=ideia.yml)

</div>

No bug, cole o final do `log.txt` (fica ao lado do .exe) — ajuda muito a achar o problema.

---

## ⚠️ Aviso

Projeto de fã, **sem ligação oficial com o PokéIdle**. O app não altera o jogo: ele só abre as páginas, lê o que aparece na tela e assiste às lives que você escolher com a sua conta. Use com bom senso e respeite as regras do jogo.

---

<div align="center">

Feito por **Rafael** · se o app te ajudou, me segue no Instagram 💜

[![Instagram](https://img.shields.io/badge/@sourafaelads-E4405F?style=for-the-badge&logo=instagram&logoColor=white)](https://www.instagram.com/sourafaelads/)

Licença [MIT](LICENSE) — use, modifique e compartilhe à vontade.

</div>
