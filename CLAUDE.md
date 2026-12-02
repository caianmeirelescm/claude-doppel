# claude-doppel — regras do projeto

Doppel for Claude: app (Tauri 2 + Rust + Svelte) que cria e gerencia várias instâncias do Claude Desktop,
uma por conta. O plano completo, com arquitetura, marcos (M0–M8) e verificação, está em
[docs/PLAN.md](docs/PLAN.md). Leia-o antes de planejar qualquer trabalho.

## Idioma

- Converse com o usuário em português do Brasil.
- O repositório é público: código, comentários, mensagens de commit, README e docs em **inglês**. O README
  tem uma seção final em português. `docs/PLAN.md` fica em português (é o documento de planejamento).

## Git flow

- Branch base: `main`. Trabalhe em `feature/<slug>` (ex.: `feature/m1-core-cli-macos`), criada de `origin/main`.
- Mensagens de commit no formato Conventional Commits, em inglês (`feat(core): …`, `fix(launcher): …`).
- **Nunca** faça push, abra PR, faça merge em `main`, crie tag ou release sem o OK explícito do usuário.
- Uma tag `v*` dispara o workflow de release (a partir do M6). Não há deploy automático.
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

## Quality gates

Rode antes de todo commit e antes de declarar qualquer coisa pronta (valem a partir do M0):

    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    pnpm -C app lint
    pnpm -C app check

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
