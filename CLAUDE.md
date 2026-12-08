# claude-doppel — regras do projeto

Doppel for Claude: app (Tauri 2 + Rust + Svelte) que cria e gerencia várias instâncias do Claude Desktop,
uma por conta. O plano completo, com arquitetura, marcos (M0–M8) e verificação, está em
[docs/PLAN.md](docs/PLAN.md). Leia-o antes de planejar qualquer trabalho.

## Idioma

- Converse com o usuário em português do Brasil.
- O repositório é público: código, comentários, mensagens de commit, README e docs em **inglês**. O README
  tem uma versão completa em português do Brasil em `README.pt-BR.md`, que deve ser mantida em sincronia com o
  `README.md` (mesmo PR). `docs/PLAN.md` fica em português (é o documento de planejamento).

## Git flow

- Branch base: `main`. Trabalhe em `feature/<slug>` (ex.: `feature/m1-core-cli-macos`), criada de `origin/main`.
- Mensagens de commit no formato Conventional Commits, em inglês (`feat(core): …`, `fix(launcher): …`).
- **Nunca** faça push, abra PR, faça merge em `main`, crie tag ou release sem o OK explícito do usuário.
- O workflow de release (`.github/workflows/release.yml`) **publica** uma release sozinho quando um push na `main` traz uma
  versão (a dos três arquivos que `scripts/check-versions.mjs` confere) sem tag `v<versão>`: mergear um bump de versão é
  publicar. Por isso, bump de versão só com OK explícito do usuário. Uma tag `v*` empurrada à mão também dispara o workflow.
- A `main` é protegida por um ruleset do GitHub: push direto é recusado, o merge exige PR com os três `Gates`
  (macOS, Windows, Ubuntu) verdes, e force push e exclusão são bloqueados. Tags `v*` não podem ser movidas nem
  apagadas. Nunca use `gh pr merge --admin` para pular essas regras.
- Identidade git deste repo: conta `caianmeirelescm`, com o e-mail noreply do GitHub (já configurado no
  `.git/config` local). Não use outro e-mail.

## Setup

- Rust estável via rustup (Homebrew). Se `cargo` não estiver no PATH:
  `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"`.
- Frontend: `pnpm install --frozen-lockfile` dentro de `app/` (a partir do M0).
- Toda worktree nova precisa desses dois passos antes dos gates.
- `app/src-tauri` embute `app/dist` em tempo de compilação (`tauri::generate_context!`). A pasta fica no git
  com um `.gitkeep`, então `cargo clippy/test --workspace` funcionam num checkout limpo sem buildar o frontend;
  `pnpm -C app build` (ou `pnpm -C app tauri build`) preenche a pasta com o bundle real.
- Sidecars (`doppel` e `doppel-launcher` dentro de `Doppel for Claude.app/Contents/MacOS/`): o `tauri.conf.json`
  **não** declara `externalBin` (o cargo exige os arquivos na compilação e os gates não os têm). Quem declara é
  `app/src-tauri/tauri.bundle.conf.json`, mesclado automaticamente por `pnpm -C app tauri build` (o script
  `app/scripts/tauri.mjs` adiciona `--config`). Para gerar o bundle:

      pnpm -C app sidecars                          # cargo build --release + cópia para app/src-tauri/binaries/<nome>-<triple>
      pnpm -C app tauri build --debug --bundles app          # no Windows: --bundles nsis

  `pnpm -C app tauri build` sem rodar `sidecars` antes falha com uma mensagem clara. `app/src-tauri/binaries/`
  fica fora do git (só `.gitkeep` e `README.md`). `pnpm -C app sidecars --debug` / `--target <triple>` existem.
  `pnpm tauri dev` não usa sidecars: o app procura o launcher ao lado do executável e nos caminhos padrão.

## Quality gates

Rode antes de todo commit e antes de declarar qualquer coisa pronta (valem a partir do M0):

    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    pnpm -C app lint
    pnpm -C app check
    pnpm -C app test

Os testes do frontend (Vitest + Testing Library, jsdom) rodam contra o backend de mentira `app/src/lib/mock.ts`, que
só é usado fora do Tauri (navegador, `pnpm -C app dev`, testes); no navegador, `?mock=claude-missing|empty|limit|no-signing|untrusted|expiring|update|update-manual|official-running`
escolhe o cenário.

Testes de integração (só macOS, precisam do Claude.app oficial instalado):
`cargo test --workspace -- --ignored`. Eles constroem instâncias **apenas em diretórios temporários**.

## Recursos compartilhados e o que precisa do OK do usuário

Estes recursos são da máquina real do usuário. Nenhum worker usa sem OK, e no máximo um por vez:

- `/Applications` (inclui `Claude.app` oficial e `Claude Personal.app`) e
  `~/Library/Application Support/Claude*`. Testes e builds de desenvolvimento nunca escrevem nesses lugares.
  Rodar `doppel adopt`, `doppel create` ou `doppel rebuild` de verdade é um passo do usuário.
- Assinatura com o certificado de desenvolvimento do usuário (`codesign`): só um worker assina por vez.
  Nunca exporte, imprima ou copie certificados ou chaves. O nome da identidade nunca vai para o repositório:
  ele vem sempre da configuração local ou de `security find-identity`.
- `tccutil reset`, `lsregister`, `killall Dock`, `osascript quit app …`: só com OK.
- Keychain: nunca leia itens (incluindo "Claude Safe Storage").
- Ferramentas de sistema (`brew install`, mudanças em `~/.zprofile` etc.): só com OK.

## Testes: regras aprendidas na prática

- **Nenhum teste mostra nada real na tela**: nada de diálogos, notificações ou apps abrindo. Processos filhos
  (launcher, `doppel`) rodam com `DOPPEL_TEST_NO_UI=1`; testes do app usam `Context::quiet()`; o `doppel-cli`
  silencia sob `cfg!(test)`. Isso já vazou duas vezes (diálogo "Update “Work”" e notificações "Work was updated").
- **Nunca execute binários de `/Applications`** (nem o Claude oficial nem instâncias reais): uma vez um worker abriu
  o Claude oficial em cima do perfil da conta da empresa. Smoke tests só em cópias temporárias, com
  `--user-data-dir` temporário.
- **Windows na CI**: roda `cargo test --workspace` inteiro e `scripts/test-install.ps1`.
- **Windows, fora do alcance de testes e builds de desenvolvimento**: o Claude instalado (`WindowsApps`),
  `%APPDATA%\Claude*`, `%LOCALAPPDATA%\Claude-Data`, `Packages\<família>`, o Menu Iniciar e o HKCU. Use
  `WindowsConfig::for_tests` ou `DOPPEL_TEST_ROOT`. Abrir o Claude oficial, instalar o Doppel ou rodar `doppel create`
  de verdade só com OK. Nunca escreva `UserChoice`, a chave `claude` nem NativeMessagingHosts, e nunca registre links de
  login. Uma sessão do Claude Code dentro do Claude Desktop vê um AppData virtualizado: testes reais só em um terminal
  aberto pelo Explorer.
- **Fixtures portáveis**: caminhos sob pastas temporárias (nunca `"/foo"` literal em crates neutros) e blocos
  `#[cfg(unix)]` sem deixar `use` sobrando quando compilados fora — foi a causa das falhas recorrentes no Windows.

## Privacidade

Nada pessoal no repositório: nada de nomes de certificado, e-mails, IDs de time, caminhos absolutos da máquina
(`/Users/...`) ou dados de contas. Use placeholders (`<identity>`, `~/`) em docs e testes.

## Segredos

Não há segredos no projeto hoje. Se surgirem (ex.: credenciais de notarização no M6), ficam em `.env` /
secrets do GitHub Actions, nunca em arquivos versionados. Nunca leia, imprima ou copie `.env*`.

## Fatos técnicos que não podem ser esquecidos

Validados na prática (detalhes em `docs/PLAN.md`):
- Nunca altere `CFBundleName` da cópia: o Electron quebra com "Unable to find helper app".
- Remova `CFBundleIconName` do Info.plist para o `.icns` personalizado aparecer.
- O `Claude-bin` precisa ser assinado com o **mesmo identificador** do pacote, com identidade estável
  (não ad-hoc); senão as permissões de privacidade (TCC) não persistem. Valide com
  `codesign -v -R="<DR do pacote>" Claude-bin`.
- O Cowork precisa do entitlement `com.apple.security.virtualization` (spike no M1).
