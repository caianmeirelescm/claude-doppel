# Doppel for Claude — gerenciador de instâncias do Claude Desktop

> **Status (2026-12-07):** M0 a M7 concluídos. Releases publicadas: **v0.1.0** (macOS), **v0.2.0** e **v0.2.1**
> (estreia no Windows e ajustes), **v0.3.0** (o Doppel se atualiza sozinho) e **v0.4.0** (card do Claude oficial). A
> atualização 0.3.0 → 0.4.0 de dentro do app foi testada de verdade no macOS e no Windows. Além do plano original:
> redesign Liquid Glass seguindo as diretrizes do macOS 27 e Fluent no Windows (`docs/DESIGN.md`), restauração de
> instâncias excluídas com os dados mantidos, instalação em uma linha (`install.sh` / `install.ps1`) e release
> automática quando a versão muda. O M8 (Linux) segue no roadmap. Pendências viram issues no GitHub. Ver "Decisões
> tomadas durante a implementação" no fim deste documento.

## Context

Hoje o Claude Desktop não suporta várias contas. Montamos à mão o "Claude Personal": uma cópia do `Claude.app` com wrapper `--user-data-dir`, bundle id próprio, ícone recolorido e assinatura com o certificado Apple Development. A assinatura é necessária para as permissões de privacidade (TCC) ficarem salvas. Tudo isso vive num script (`~/.local/bin/rebuild-claude-personal` + `~/.local/share/claude-personal/recolor.swift`).

O **Doppel for Claude** (repositório `claude-doppel`) transforma isso num produto: um app GUI que cria, personaliza (nome e ícone), assina, atualiza e remove até N instâncias (padrão 10). Cada instância ganha um launcher que, ao abrir, detecta se o Claude oficial foi atualizado e oferece reconstruir. Esse aviso pode ser ligado ou desligado por instância. A arquitetura já nasce preparada para Windows e Linux.

Decisões do usuário: **Tauri 2 + Rust**, nome **Doppel for Claude** (repositório e pasta `claude-doppel`; crates e CLI continuam `doppel`), fonte de atualização **o Claude.app instalado** (sem baixar nada da rede), código aberto num **repositório público no GitHub** da conta `caianmeirelescm`.

## O que aprendemos (e vira requisito)

Tudo isto foi validado na prática com o Claude Personal:
- **Nunca alterar `CFBundleName`.** O Electron usa esse valor para achar os Helpers.
- **Ícone:** o `.icns` só aparece se a chave `CFBundleIconName` for removida do Info.plist, porque o `Assets.car` tem prioridade.
- **TCC:** o pacote e o processo real (`Claude-bin`) precisam ter **a mesma identidade de assinatura**. Sequência que funciona:
  1. `codesign --deep --sign ID app`
  2. `codesign -i <bundle-id> --sign ID Claude-bin`
  3. `codesign --sign ID app`
  4. Verificação com `codesign -v -R=<DR do pacote> Claude-bin`.

  Assinatura ad-hoc = permissões não persistem.
- **Bundle id e pasta de dados estáveis:** permissões e login sobrevivem a rebuilds.
- **Login OAuth (`claude://`):** o callback vai para a instância que estiver aberta, então as outras precisam estar fechadas durante o login.
- **Sem hardened runtime:** a cópia é assinada sem ele, então não precisa de entitlements (JIT, microfone etc. funcionam).

## Arquitetura

Pasta: `claude-doppel/` (raiz deste repositório). Monorepo com Cargo workspace + frontend:

```
claude-doppel/
├── Cargo.toml                 # workspace
├── crates/
│   ├── doppel-core/           # modelo, store, versões, ícones, trait Platform (sem dependência de SO)
│   ├── doppel-platform/       # implementações: macos/ (agora), windows/ e linux/ (stubs com cfg)
│   ├── doppel-launcher/       # binário minúsculo que vira o executável principal de cada instância
│   └── doppel-cli/            # `doppel` headless (list/create/rebuild/delete/adopt/doctor)
├── app/
│   ├── src-tauri/             # Tauri 2: comandos que chamam doppel-core/platform; sidecars launcher+cli
│   └── src/                   # UI: Svelte 5 + TypeScript + Vite
├── assets/                    # ícone do Doppel, fixtures de teste
└── docs/                      # ARCHITECTURE.md, PORTING.md
```

### doppel-core
- **Modelo `Instance`:** `id` (uuid), `slug` (imutável), `name` (editável), `bundle_id`, `app_path`, `data_dir`, `icon: IconSpec`, `update_check: bool`, `skipped_version: Option<String>`, `built_from_version`, `created_at`.
- **`IconSpec`:**
  - `Preset { bg, star }`, que recolore a estrela do Claude (porte de `recolor.swift` para o crate `image`: interpola pelo canal verde, faixa 145–235, e preserva a sombra);
  - `Custom { png_path }`, uma imagem do usuário recortada em squircle com sombra;
  - opcional `badge` (letra/emoji no canto).
- **Settings:**
  - `base_app_path` (autodetecção);
  - `signing_identity`;
  - `max_instances` (padrão e teto 10);
  - `default_update_check`.
- **Store:** JSON em `~/Library/Application Support/Doppel/instances.json` (crate `directories`, multi-SO), com `schema_version` para migrações e lock de arquivo (`fs4`) contra rebuilds concorrentes.
- **Versões:** compara `CFBundleShortVersionString` (`7.37095.0`) numericamente por segmento.
- **Trait `Platform`:** `discover_base()`, `base_version()`, `build(instance)`, `delete(instance, keep_data)`, `is_running()`, `quit()`, `launch()`, `render_icon()`, `signing_identities()`.
- **`InstanceStrategy`:** `BundleCopy` (macOS) | `Shortcut` (Windows/Linux). A UI esconde o que não se aplica, por exemplo o toggle de update no Windows.

### doppel-platform/macos (build de uma instância)
1. Validar: base existe, instância fechada (senão oferece `osascript quit app id …`), limite de instâncias.
2. **Copiar com APFS clone:** `cp -cR` (clonefile) para `/Applications/.<Name>.doppel-tmp.app`. Isso economiza a maior parte dos ~660 MB por cópia.
3. Renomear `MacOS/Claude` para `MacOS/Claude-bin` e instalar o `doppel-launcher` como `MacOS/Claude`. É Mach-O, não script, então a assinatura do pacote fica "limpa".
4. Info.plist (crate `plist`):
   - `CFBundleIdentifier`, `CFBundleDisplayName`;
   - chave nova `DoppelInstanceId`;
   - remover `CFBundleIconName`;
   - **não tocar** em `CFBundleName`.
5. Gerar o `.icns` (crate `icns`, tamanhos de 16 a 1024) a partir do `IconSpec`.
6. `xattr -cr`, depois a sequência de assinatura validada acima e a verificação do DR. Se falhar, aborta e mantém a versão antiga.
7. **Troca atômica:** a antiga vai para a Lixeira (crate `trash`), e a temporária é renomeada para `/Applications/<Name>.app`. Em seguida `lsregister -f` e `killall Dock`.
8. Gravar `built_from_version` no store.

Bundle id de novas instâncias: `com.anthropic.claudefordesktop.doppel.<slug>`. Pasta de dados: `~/Library/Application Support/Claude-<slug>`. **Renomear** muda só o nome exibido e o nome do .app. Slug, bundle id e pasta de dados ficam iguais, então login e permissões são preservados.

### doppel-launcher (o checador de atualização ao abrir)
Binário Rust pequeno (sem runtime pesado, abre em menos de 50 ms):
1. Lê `DoppelInstanceId` do próprio Info.plist e a configuração da instância no store central. A configuração fica **fora** do pacote, para não quebrar a assinatura quando o toggle muda.
2. Se `update_check` está ligado, a versão do Claude.app base é maior que `built_from_version` e não é a `skipped_version`, mostra um diálogo nativo (crate `rfd`):
   > "O Claude foi atualizado (x → y). Atualizar <Name> agora?"

   Opções: **Atualizar** / **Agora não** / **Pular esta versão**.
3. **Atualizar:** dispara `doppel rebuild <id> --launch` destacado (`setsid`) e sai. A CLI espera o launcher terminar, reconstrói, notifica e reabre a instância.
4. Caso contrário, `exec` do `Claude-bin --user-data-dir=<data_dir> "$@"`. O processo final é o `Claude-bin`, com a mesma identidade do pacote.
5. Se faltar o base, o store ou a CLI, apenas abre a instância (nunca bloqueia o uso).
6. Modo `DOPPEL_DRY_RUN=1` imprime o comando em vez de executar (usado nos testes).

### doppel-cli
`doppel list | create --name --preset | rebuild <id|--all> [--launch] | delete <id> [--keep-data] | adopt <app> | doctor | login <id>`.
- **`adopt`** importa o "Claude Personal" atual: detecta o wrapper, mantém o bundle id `.personal`, o slug `personal` e a pasta `Claude-Personal`, e depois faz um rebuild com o launcher novo.
- **`login <id>`** fecha as outras instâncias e o Claude oficial, e abre só a escolhida (resolve o callback `claude://`).
- **`doctor`** verifica:
  - assinatura/DR do `Claude-bin`;
  - se o wrapper está intacto;
  - versões defasadas;
  - para qual instância o host nativo do "Claude in Chrome" (`NativeMessagingHosts`) está apontando.

### app (Tauri 2 + Svelte)
- **Tela de boas-vindas quando o Claude Desktop não está instalado.** Ela aparece antes de tudo e bloqueia o resto do app.
  - **Detecção:**
    - `discover_base()` procura pelo bundle id oficial `com.anthropic.claudefordesktop` via Spotlight (`mdfind`);
    - se não achar, tenta `/Applications` e `~/Applications`;
    - ignora qualquer app que tenha a chave `DoppelInstanceId` (uma instância nunca pode virar o modelo);
    - no Windows, usa `Get-AppxPackage`/PackageManager.
  - **Conteúdo:**
    - texto explicando que o Doppel cria instâncias a partir do Claude Desktop oficial;
    - botão **"Baixar o Claude Desktop"**, que abre `https://claude.ai/download` no navegador padrão (plugin `opener` do Tauri);
    - botão **"Já instalei em outro lugar…"**, que abre um seletor de arquivo e valida o bundle id.
  - **Continuar sozinho:** o app observa `/Applications` (crate `notify`, via FSEvents/ReadDirectoryChanges) e avança automaticamente quando o Claude aparece. Também há um botão "Verificar de novo".
  - **Fallbacks:**
    - se o Claude sumir depois (o usuário desinstalou), o mesmo aviso aparece como banner, e criar ou reconstruir instâncias fica desabilitado;
    - as instâncias já existentes continuam abrindo normalmente, porque o launcher nunca bloqueia;
    - a CLI faz a mesma checagem e mostra a mesma mensagem com o link.
- **Instâncias:** grid de cards com ícone, nome, versão, status (aberta / desatualizada / quebrada) e ações Abrir, Entrar na conta, Reconstruir, Editar, Excluir. O botão "Nova instância" fica desabilitado ao atingir o limite.
- **Criar/Editar:** nome, editor de ícone (paleta de presets com cores de fundo/estrela, upload de imagem, badge) com **preview ao vivo** renderizado pelo Rust (PNG em base64), toggle "Verificar atualizações ao abrir". Salvar dispara o rebuild com barra de progresso, via eventos Tauri emitidos por etapa.
- **Configurações:** caminho do Claude.app base, identidade de assinatura (lista do `security find-identity`), máximo de instâncias, padrão do toggle, botão "Reconstruir todas desatualizadas".
- **Assinatura (decisão de 2026-12-01: certificado local como padrão):** na primeira execução o Doppel gera um certificado autoassinado **"Doppel Local Signing"** na máquina do usuário (validade longa, sem conta Apple). A confiança para codeSign é aprovada pelo usuário no prompt do macOS. Ele é a identidade padrão de todas as instâncias. Um certificado Apple Development pode ser escolhido nas configurações. Ad-hoc é último recurso, com aviso de que as permissões não persistem. Nenhum certificado de quem desenvolve o Doppel é usado ou distribuído.
- **Sidecars:** `doppel-launcher` e `doppel-cli` vão embutidos via `externalBin`. Há uma opção "Instalar comando `doppel` no terminal" (symlink em `~/.local/bin`).
- **O próprio app:** nome exibido "Doppel for Claude" (`Doppel for Claude.app`).
- **Ícone do Doppel:** desenho **original** (ex.: duas silhuetas/janelas sobrepostas), **sem** usar a estrela/logo do Claude. Os ícones das *instâncias* podem recolorir a estrela porque são gerados localmente a partir do Claude.app instalado do usuário, sem redistribuir o logo.
- **Assinatura do app:** assinado com Apple Development para uso local. Developer ID + notarização ficam para quando for distribuído.

## Porte (Windows/Linux) — desenhado agora, implementado depois
- **Windows:** estratégia `Shortcut`. Referência: [vodongha/claude-desktop-clone](https://github.com/vodongha/claude-desktop-clone) (MIT, só PowerShell, sem GUI). O que ele já comprovou:
  - o app vem como **MSIX** em `C:\Program Files\WindowsApps\Claude_<versão>…\app\Claude.exe`. O caminho muda a cada versão, então o launcher resolve o executável em tempo de execução (`Get-AppxPackage`; no Rust, via API `PackageManager`/WinRT) e as atualizações ficam automáticas (o toggle fica oculto);
  - a pasta de dados **precisa** ficar em `%APPDATA%\<nome>`. O serviço da VM do Cowork procura o `vm_bundles` ali e ignora o `--user-data-dir`;
  - **só uma VM do Cowork roda por vez** no computador, mesmo com várias janelas de chat abertas. A UI deve avisar;
  - o ícone precisa ser copiado para um caminho estável (o `.ico` dentro de `WindowsApps` some quando o app atualiza);
  - o launcher é um executável pequeno (o `doppel-launcher` compilado para Windows), dispensando o truque de `.vbs`. Os atalhos `.lnk` ganham ícone próprio (crate `ico`) e `AppUserModelID` distinto.

  Sem cópia e sem assinatura.
- **Linux:** (atualizado 2026-12-02) existe o Claude Desktop oficial para Linux em beta (`.deb` para Ubuntu 22.04+/Debian 12+, atualiza via apt, Cowork com QEMU/KVM). Estratégia `Shortcut` com arquivos `.desktop` chamando `claude-desktop --user-data-dir=...`, `StartupWMClass` distinto e ícone PNG. Começa com spike (Electron? pasta de dados? WM_CLASS? keyring compartilhado?). Detalhes em `docs/PORTING.md`.
- O que é específico do macOS fica isolado em `doppel-platform/macos`. Core, CLI e UI são compartilhados. Documentar em `docs/PORTING.md`.

## Marcos
1. **M0 – Scaffold + repositório:** workspace Cargo, `create-tauri-app` (Svelte/TS), `git init`, primeiro commit e **repositório público `caianmeirelescm/claude-doppel` no GitHub** (`gh repo create caianmeirelescm/claude-doppel --public --source . --push`, com a sessão do `gh` logada nessa conta). Configurar descrição, tópicos (`claude`, `claude-desktop`, `multi-account`, `tauri`, `macos`), CI do GitHub Actions (matriz macOS/Windows/Ubuntu: `cargo check/clippy/test`, lint do front) e os arquivos da seção "Repositório e documentação".
2. **M1 – Core + CLI no macOS:** fazer tudo o que o script atual faz, já com clonefile, troca atômica e launcher Mach-O. Rodar `doppel adopt` no Claude Personal e trocar `~/.local/bin/rebuild-claude-personal` por um atalho para `doppel rebuild personal`.
3. **M2 – Launcher com checador de atualização:** diálogo, pular versão, rebuild + relançar.
4. **M3 – GUI:** lista, criar, editar, excluir, progresso, limite de instâncias.
5. **M4 – Editor de ícone:** presets, upload, badge, preview.
6. **M5 – Assinatura:** seleção de identidade, assistente de certificado autoassinado, doctor.
7. **M6 – Empacotamento e release:** `Doppel for Claude.app`/.dmg assinado, instalação do comando CLI, workflow de release no GitHub Actions (tag `v*` gera o `.dmg` e anexa a uma GitHub Release), README finalizado com screenshots/GIF, atualizar `~/.claude/CLAUDE.md` para apontar para o Doppel.
8. **M7/M8 – Windows e Linux:** spikes e depois backends `Shortcut`. O backend do Windows está implementado (issue #9): decisões em `docs/spikes/m7-windows.md` e arquitetura em `docs/ARCHITECTURE.md#windows`.

## Repositório e documentação
**Nome e marca:** "Claude" é marca da Anthropic. Usamos "claude-doppel" no repositório (uso descritivo, padrão comum da comunidade) e "Doppel for Claude" no app, nunca "Claude Doppel", que soaria como produto oficial. O aviso "não oficial, sem vínculo com a Anthropic" fica no README e na tela Sobre. Se a Anthropic pedir, renomeamos (o GitHub redireciona o endereço antigo).

Repositório público `github.com/caianmeirelescm/claude-doppel`. Arquivos:
- **`README.md` completo** (em inglês, com seção em português no final, como no repo de referência):
  1. o que é e por que existe (uma conta por instância, lado a lado) + screenshot/GIF;
  2. aviso: ferramenta não oficial, sem vínculo com a Anthropic, não redistribui o Claude (só copia e relança o app instalado);
  3. requisitos: macOS 13+, Claude Desktop oficial instalado (link `claude.ai/download`), assinatura feita pelo certificado local que o próprio Doppel cria (Apple Development opcional);
  4. **instalação:** baixar o `.dmg` da página de Releases; compilar do código (Rust, Node/pnpm, `pnpm tauri build`); instalar o comando `doppel` no terminal;
  5. **uso pela GUI:** primeira abertura, criar instância, nome e ícone, entrar na conta (fechar as outras por causa do `claude://`), permissões de privacidade, atualizações ao abrir (toggle), reconstruir, excluir;
  6. **uso pela CLI:** referência de todos os subcomandos com exemplos;
  7. **como funciona:** `--user-data-dir`, cópia com clonefile, launcher, assinatura e TCC, por que nunca mexer no `CFBundleName`;
  8. limitações conhecidas: Cowork (uma VM por vez), host nativo do Claude in Chrome, prompt do Keychain, cópia não se auto-atualiza;
  9. solução de problemas (tabela sintoma → correção);
  10. roadmap (Windows, Linux), contribuição, licença e créditos (artigo do rflpazini, `vodongha/claude-desktop-clone` e `Zoltak-Dev/ai-multi-instance`).
- `LICENSE` (MIT), `CONTRIBUTING.md` (setup de dev, padrões, como rodar os testes de integração), `CHANGELOG.md`, `SECURITY.md`, templates de issue/PR em `.github/`, `docs/ARCHITECTURE.md`, `docs/PORTING.md`, `docs/PLAN.md` (este plano).
- Nada pessoal no repositório: sem nomes de certificado, e-mails ou caminhos da máquina; a identidade de assinatura vem sempre da configuração local.

## Isolamento opcional do Claude Code/Cowork por instância
Por padrão, as instâncias isolam só o login. O Claude Code e o Cowork embutidos continuam usando o `~/.claude` compartilhado. Ideia tirada do repo de referência: um campo opcional `claude_config_dir` por instância (ex.: `~/.claude-personal`). O launcher passa esse valor como `CLAUDE_CONFIG_DIR` antes do `exec`, e a memória e as configurações daquela conta ficam separadas. Fica como toggle no editor da instância, desligado por padrão.

## Riscos e mitigação
- **Cowork no macOS (spike obrigatório no M1):** o Claude original tem o entitlement `com.apple.security.virtualization` (o Cowork usa o Virtualization.framework). A cópia hoje é assinada **sem entitlements**, então o Cowork provavelmente não sobe nas instâncias.

  Correção planejada: extrair os entitlements do original e remover os que dependem do time da Anthropic (`application-identifier`, `team-identifier`, `keychain-access-groups`). O restante (virtualization, audio-input, camera, apple-events etc.) é reaplicado ao assinar o `Claude-bin`.

  Também é preciso verificar se, como no Windows, a VM ignora o `--user-data-dir` e se só uma VM roda por vez.
- **Auto-update (Squirrel) dentro da cópia:** o ShipIt valida a atualização contra o DR do app em execução. Como o DR é nosso, a atualização é rejeitada e a cópia não é sobrescrita. Validar no M2, e o `doctor` detecta wrapper perdido e oferece reparo.
- **Anthropic mudar a estrutura do app** (nome do executável, fuses do Electron, integridade do asar, que não tocamos): o build valida os pressupostos antes e falha com mensagem clara, sem deixar a instância antiga quebrada.
- **Host nativo do Claude in Chrome sobrescrito pela última instância aberta:** o `doctor` mostra para qual instância ele aponta.
- **Item "Claude Safe Storage" compartilhado no Keychain:** pode aparecer um prompt após o rebuild. Documentar "Sempre Permitir".

## Verificação
- **Testes unitários (core):**
  - comparação de versões;
  - slug e bundle id;
  - migração do store;
  - edição de plist em fixture;
  - golden test do recolor/ícone (PNG de fixture com tolerância).
- **Integração macOS** (`cargo test -- --ignored`): constrói uma instância a partir do Claude.app real num diretório temporário (fora de `/Applications`) e verifica:
  - `codesign --verify --deep --strict`;
  - `Claude-bin` satisfaz o DR do pacote;
  - `CFBundleName` intacto e `CFBundleIconName` ausente;
  - `.icns` presente;
  - o launcher com `DOPPEL_DRY_RUN=1` imprime o `exec` correto e mostra o diálogo quando `built_from_version` é rebaixado.
- **E2E manual:**
  0. Teste da tela de boas-vindas, simulando ausência com `base_app_path` apontando para um caminho inexistente e um override de teste da detecção:
     - a tela aparece e "Baixar" abre `claude.ai/download`;
     - "Localizar…" rejeita um app que não é o Claude e também uma instância do Doppel;
     - restaurado o caminho, o app avança sozinho.
  1. `doppel adopt` no Claude Personal: o login continua.
  2. Criar "Teste A" e "Teste B" com ícones diferentes e abrir as três instâncias junto com o Claude da empresa.
  3. Fazer login via "Entrar na conta".
  4. Conceder acesso ao Chrome/Firefox em Arquivos e Pastas, reconstruir e confirmar que a permissão persiste.
  5. Rebaixar `built_from_version`, abrir e confirmar que o diálogo aparece. Testar Atualizar, Pular e toggle desligado (sem diálogo).
  6. Renomear a instância e confirmar que login e permissões continuam.
  7. Tentar criar uma 11ª instância e confirmar que é bloqueado.
  8. Excluir com e sem manter os dados.
- **Repositório:** o repo `caianmeirelescm/claude-doppel` está público, a CI passa nos três SOs, e o README foi seguido do zero numa conta de usuário limpa do macOS (instalar → criar instância → logar) sem passos faltando.

## Decisões tomadas durante a implementação (2026-12-02, atualizado em 2026-12-07)

- **Assinatura:** o padrão é o certificado local "Doppel Local Signing" criado na máquina (validade de 20 anos);
  Apple Development é opcional; ad-hoc é o último recurso. Testado de verdade: as permissões de privacidade (TCC)
  persistem entre rebuilds. Detalhes em `docs/signing.md`.
- **Entitlements:** os 10 não restritos (inclusive `virtualization`) são reaplicados; os do time da Anthropic
  (`application-identifier`, `team-identifier`, `keychain-access-groups`) não podem ser usados por uma cópia
  re-assinada. Consequência conhecida: a instância **não consegue vincular o computador** a uma sessão do Claude
  (chave de hardware no grupo restrito), então pastas locais não podem ser anexadas ao Cowork numa instância.
- **Design:** Liquid Glass no macOS seguindo o macOS 27 (vidro só na camada de controles; cards opacos); o porte
  para Windows usará Fluent/WinUI 3, verificando as diretrizes atuais da Microsoft antes.
- **Pasta das instâncias:** `/Applications` se tiver permissão de escrita, senão `~/Applications`, igual ao instalador.
- **Exclusão e restauração:** excluir mantendo os dados registra a instância; "Restore a deleted instance…" /
  `doppel restore` a traz de volta com o mesmo slug, bundle id e pasta de dados.
- **Distribuição sem Developer ID:** `install.sh` baixa com `curl` (sem o atributo de quarentena) e confere o
  SHA-256; o `.dmg` exige "Abrir Mesmo Assim" no macOS 15+. Notarização fica opcional no roadmap.
- **Releases:** publicadas automaticamente quando um push na `main` traz uma versão sem tag (bump de versão = publicar,
  só com OK do usuário); uma publicação por vez (`queue: max`), tag criada no commit do build, pré-releases nunca
  viram "latest".
- **Atualização do próprio Doppel (2026-12-07):** checagem leve das releases do GitHub em vez do plugin updater do
  Tauri. O app baixa só o `SHA256SUMS.txt` da última release, tira a versão dos nomes dos arquivos e, pelo botão
  "Update to …", baixa o arquivo do sistema, confere o SHA-256 e instala (macOS: troca do `.app` com dois `rename`;
  Windows: instalador NSIS silencioso, com os sidecars renomeados antes porque instâncias abertas os usam). Sem chave
  de assinatura própria: mesmo modelo de confiança do `install.sh`/`install.ps1`. Checagem ao abrir ligada por padrão
  (`check-app-updates`). A interface fica numa seção "Doppel for Claude" no topo do **Settings**, não no About, como
  na maioria dos apps e na orientação da Microsoft (o About do Windows é uma seção do Settings); o About só avisa e
  leva até lá. No macOS, "Check for Updates…" fica no menu do app logo abaixo de "About", como no Claude Desktop, e
  abre o Settings já checando.
- **Linux:** existe o Claude Desktop oficial para Linux em beta (`.deb`, Ubuntu/Debian); o porte usará atalhos
  `.desktop` com `--user-data-dir` (ver `docs/PORTING.md`).
- **Card do Claude oficial (2026-12-07):** o Claude instalado aparece primeiro no grid como um card só de leitura,
  fora do limite de instâncias, com **Open** ou, enquanto está aberto, **Quit**, como os cards das instâncias. Nada
  nele é alterado e o `doppel list` continua listando só instâncias. No Windows, o card mostra e fecha só a edição
  que ele exibe (download do site ou Microsoft Store, filtrada pela família do pacote). O login do Windows não fecha
  nada: ele abre a instância escolhida, e a pessoa entra com o código por e-mail ou colando o link, com os outros apps
  abertos. Só o login do macOS fecha os outros apps antes, e lá existe um único app oficial.
- **Proteção do repositório (2026-12-07):** um ruleset na `main` exige PR com os três `Gates` (macOS, Windows,
  Ubuntu) verdes e bloqueia force push e exclusão. Não exige aprovação, porque a conta que revisa os PRs não é
  colaboradora do repositório; a conta dona pode pular as regras. As tags `v*` não podem ser movidas nem apagadas.
  Criar tag continua liberado: num repositório de conta pessoal o GitHub não aceita o app do GitHub Actions como
  exceção, e o workflow de release precisa criar a tag (só a conta dona tem acesso de escrita). Relato privado de
  vulnerabilidade (que o `SECURITY.md` já indicava) e alertas do Dependabot ligados.
