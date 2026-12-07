# Passagem de trabalho: atualização automática do Doppel for Claude

> **Remove this file before merging.**

Branch `feature/self-update`, criada de `origin/main` (aa9cc74). Nada de PR, tag, segredo ou bump de versão até
agora.

## Objetivo

Deixar o Doppel for Claude se atualizar sozinho, no macOS e no Windows. Hoje o usuário precisa rodar `install.sh` /
`install.ps1` de novo ou baixar um `.dmg` / `-setup.exe` novo. O Claude e as instâncias não entram nisto: no macOS as
instâncias se reconstroem a partir do Claude instalado, e no Windows são atalhos para ele.

Pronto significa:

- indicador "nova versão" e ação de atualizar no app (About), nos temas Liquid Glass e Fluent, com cenários no mock e
  testes Vitest;
- o workflow de release produz o que o atualizador precisa;
- README.md e README.pt-BR.md (no mesmo PR), CHANGELOG e docs atualizados;
- todos os gates do CLAUDE.md passando.

## Opções avaliadas

1. **Plugin updater do Tauri 2.** Precisa de uma chave de assinatura (`TAURI_SIGNING_PRIVATE_KEY` nos secrets do
   GitHub), `createUpdaterArtifacts`, arquivos `.sig` e um `latest.json` gerado pela release. Ganha uma assinatura
   própria das atualizações. Em troca:
   - exige gerenciar uma chave nova (se ela se perder, as instalações existentes param de atualizar);
   - os builds locais e os builds de teste da release quebram sem a chave;
   - a proteção extra é limitada, porque a chave fica nos secrets do mesmo repositório.
2. **Checagem leve das releases do GitHub (escolhida).** Ao abrir (se a configuração estiver ligada) ou pelo botão,
   o app baixa só o `SHA256SUMS.txt` de `releases/latest/download/`. É um download comum, sem API, então não tem
   limite de chamadas. A versão sai dos nomes `Doppel-for-Claude_<versão>_<plataforma>`. O botão "Update to X" baixa
   o arquivo desta plataforma, confere o SHA-256 e instala do mesmo jeito que `install.sh` / `install.ps1`.

**Por que a opção 2:** não precisa de segredo nem de chave, segue o mesmo modelo de confiança dos scripts de
instalação (HTTPS do GitHub + checksum da própria release) e a release atual já publica tudo o que ela usa.

## Como funciona

- **Download:** com o `curl` do sistema (`/usr/bin/curl`; no Windows, `System32\curl.exe` sem janela de console),
  só HTTPS, inclusive nos redirecionamentos. Não marca quarentena no macOS nem "mark of the web" no Windows.
- **macOS (`.app.zip`):**
  1. descompacta com `ditto` numa pasta temporária ao lado do app;
  2. confere o bundle id, a versão e `codesign --verify --deep --strict`;
  3. troca os dois apps com dois `rename` (o antigo volta se o segundo falhar);
  4. um `/bin/sh` espera o processo terminar e faz `open` do app novo.

  Só atualiza um `Doppel for Claude.app` instalado, numa pasta gravável, fora do App Translocation. Senão a UI
  mostra o motivo e oferece a página da release.
- **Windows (`-setup.exe`):**
  - roda o instalador NSIS destacado com `/S /UPDATE /R /D=<pasta do app>`. Conferido no template do Tauri 2.13: o
    modo silencioso fecha o app pelo Restart Manager, `/R` reabre o app no fim e `/UPDATE` não cria atalhos novos;
  - instâncias abertas mantêm o `doppel-launcher.exe` rodando, e o Windows não deixa sobrescrever um executável em
    uso, mas deixa renomear. Antes de instalar, cada sidecar (`doppel-launcher.exe`, `doppel.exe`) é renomeado para
    `<nome>.old` e copiado de volta. As sobras são apagadas numa próxima abertura (`clean_leftovers`);
  - só atualiza uma instalação NSIS, reconhecida pelo `uninstall.exe` ao lado do executável.
- **Nunca em testes:** `self_update_allowed()` é falso sob `cfg(test)` e com `DOPPEL_TEST_NO_UI`. O front usa o mock
  fora do Tauri.
- **Configuração nova:** `check-app-updates` (padrão: ligada), também na CLI (`doppel settings set
  check-app-updates off`).

## O que está feito

- `crates/doppel-core/src/model.rs`, `store.rs`: campo `Settings.check_app_updates` (serde default `true`).
- `crates/doppel-cli/src/ops/settings.rs`, `render.rs`, `args.rs`, `tests/cli_integration.rs`: chave
  `check-app-updates`.
- `app/src-tauri/src/updater.rs` (novo): leitura do `SHA256SUMS.txt`, `check`, download + SHA-256, `install` por
  plataforma, `swap`, `free_sidecars`, `clean_leftovers`, `Curl`, com testes.
- `app/src-tauri/src/service.rs`: `check_for_update` e `install_update`, com testes.
- `app/src-tauri/src/commands.rs`: comandos `check_for_update` e `install_update`. Este último segura o lock de
  build e fecha o app 800 ms depois do sucesso.
- `app/src-tauri/src/lib.rs`, `events.rs`, `state.rs`, `testing.rs`: registro dos comandos, evento
  `update-progress`, `PendingUpdate` guardado no estado e `FakeFetch` para testes.
- `app/src-tauri/Cargo.toml`: `semver`, `sha2`, `tempfile` (saiu de dev-dependencies) e `plist` (só macOS). Todos já
  estavam no `Cargo.lock`.
- Front:
  - `lib/types.ts`, `lib/api.ts`, `lib/store.svelte.ts`: checagem ao abrir, toast de versão nova, instalação e fases;
  - `components/UpdateSection.svelte` (novo), `components/AboutPage.svelte`: seção "Updates" no About;
  - `App.svelte`, `app.css`, `styles/theme-macos.css`, `styles/theme-windows.css`: ponto no item About da barra
    lateral, também em alto contraste;
  - `lib/strings.ts`: seção `update`. O aviso diz "New version of Doppel available", porque "Update available" já é
    o status de instância desatualizada;
  - `lib/mock.ts`: cenários `?mock=update` e `?mock=update-manual`, controles `update`, `failCheck`, `failUpdate`,
    `holdUpdate` e `restarted`;
  - `tests/update.test.ts` (novo, 8 testes).

## O que falta

- [ ] Compilar e rodar os gates Rust (`cargo clippy`, `cargo test`). O `updater.rs` nunca passou por clippy nem
      teste, e erros de compilação são prováveis (ver "Gates" abaixo).
- [ ] Testar de verdade, com OK do usuário (ver "Como testar").
- [ ] Workflow de release (opcional): no job `publish`, conferir que o `SHA256SUMS.txt` lista os três arquivos que o
      atualizador espera (`_aarch64.app.zip`, `_x64-setup.exe`, `_arm64-setup.exe`) para a versão.
- [ ] README.md e README.pt-BR.md: seção "Updating Doppel" (botão no About, checagem ao abrir e como desligar, o que
      é baixado, privacidade: uma requisição ao GitHub ao abrir) e a chave nova na tabela da CLI.
- [ ] CHANGELOG (Unreleased), `docs/ARCHITECTURE.md` (módulo `updater`), `docs/PLAN.md` (decisão tomada) e a lista
      de cenários do mock no `CLAUDE.md` (`update`, `update-manual`).
- [ ] `install.ps1` (opcional): aplicar o mesmo truque de renomear os sidecars, que hoje falha com instâncias abertas.
- [ ] Apagar este `HANDOFF.md` antes do merge.
- [ ] Ideia para depois: no macOS cada instância guarda o próprio launcher, que só muda quando ela é reconstruída.

## Como testar

- Gates: os seis do `CLAUDE.md`.
- No navegador: `pnpm -C app dev` e abrir `?mock=update`, `?mock=update-manual` (e `&platform=windows` para o tema
  Fluent). Ir em About.
- De verdade, só com OK do usuário, porque escreve em `/Applications` ou na pasta de instalação:
  1. instalar uma versão mais antiga com `DOPPEL_VERSION=v0.2.0` no `install.sh` / `install.ps1`, num build que já
     tenha este código. Ou seja: só depois que existir uma release com ele e outra mais nova;
  2. no Windows, abrir uma instância antes, para conferir que o launcher em uso não bloqueia o instalador;
  3. clicar "Update to X" e conferir que o app reabre na versão nova, com as instâncias intactas.

## Perguntas em aberto para o usuário

- Confirmar a opção 2 (sem chave de assinatura). Se preferir o plugin do Tauri, é preciso gerar a chave e adicionar
  os secrets: a UI, o mock e os testes servem para os dois caminhos.
- A checagem ao abrir vem ligada por padrão (uma requisição ao GitHub por abertura). Está ok, ou prefere desligada?
- Fazer o mesmo ajuste no `install.ps1` neste PR ou em outro?

## Gates

Rodados no Windows ARM64 (VM lenta):

| Gate | Situação |
|---|---|
| `cargo fmt --all -- --check` | passou |
| `cargo clippy --workspace --all-targets -- -D warnings` | não rodou (a VM não terminou o primeiro build) |
| `cargo test --workspace` | não rodou |
| `pnpm -C app lint` | passou |
| `pnpm -C app check` | passou |
| `pnpm -C app test` | passou (111 testes, 13 arquivos) |
