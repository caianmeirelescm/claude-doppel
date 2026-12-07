# Hand-over: o app oficial do Claude como card somente leitura

> **Remove this file before merging.**

Branch `feature/official-app-card`, criada de `origin/main` em `aa9cc74`. Trabalho começado na VM Windows 11 ARM64 e
pausado porque a VM travava.

## Objetivo

Mostrar o Claude Desktop oficial instalado como o primeiro card do grid de instâncias, no macOS e no Windows. O card
mostra nome, ícone, versão, se está aberto e uma tag "Official app". A única ação é **Open**. Não oferece editar,
reconstruir/reparar, excluir, entrar na conta nem trocar o ícone, e não conta para o limite de 10 instâncias. Quando o
Claude não está instalado, a tela de boas-vindas continua aparecendo no lugar dele.

## Decisões e por quê

- **`Platform::launch_official(&BaseApp)` novo, com padrão `Unsupported`.** O padrão nunca cai num lançamento de
  instância: no Windows isso passaria pelo launcher com um id de instância.
- **macOS: `open -a <Claude.app>` sem `--args` e sem `--env`.** É o mesmo que o Dock faz. O Claude usa o próprio perfil,
  e se já estiver aberto vem para a frente.
- **Windows: o alias de execução do pacote sem argumentos e, se falhar, o `IApplicationActivationManager` com
  argumentos vazios. Nunca o `Claude.exe` direto.** Fora do pacote ele perderia a identidade do pacote, e com ela as
  pastas redirecionadas e o próprio perfil. As variáveis `DOPPEL_*`, `CLAUDE_USER_DATA_DIR`, `CLAUDE_CONFIG_DIR`,
  `NODE_OPTIONS` e `ELECTRON_RUN_AS_NODE` são removidas, como nas instâncias. Com `DOPPEL_TEST_ROOT`, o backend só tenta
  o `Claude.exe` do pacote falso dentro da pasta de teste.
- **`doppel list` não mudou.** O app oficial não é uma instância, o `--json` continua estável para scripts, e a versão
  dele já aparece na coluna `BASE`. Isso está documentado nos dois READMEs.
- **O card fica na lista (`InstanceList.official`), não no `AppStatus`.** A lista é atualizada a cada 4 s, então o
  estado "aberto" acompanha. O ícone vem por um comando separado (`official_icon`), lido uma vez por caminho + versão,
  para não mandar um PNG a cada atualização.
- **A detecção do Claude roda uma vez por atualização.** `ops::list::list_against` recebe a versão já encontrada; no
  macOS a detecção roda o `mdfind`.
- **Visual:** é o mesmo card opaco de uma instância. A tag "Official app" tem **contorno** (texto `--text-2`, borda
  `--text-3`), para nunca parecer um status, que são chips preenchidos. Há um botão simples **Open** e o mesmo texto
  nos dois sistemas.
- **Sem instâncias:** o card oficial aparece acima do estado vazio ("No instances yet"), então quem acabou de instalar
  não vê mais uma tela vazia.

## O que está feito (arquivos)

Rust:

- `crates/doppel-core/src/platform.rs`: `launch_official` com padrão `Unsupported`, mais o teste.
- `crates/doppel-platform/src/macos/mod.rs`: `launch_official` com `open -a`.
- `crates/doppel-platform/src/windows/launch.rs`: `Start::official()`, `official()`, `activate()` extraído, mais o teste
  "sem argumentos".
- `crates/doppel-platform/src/windows/mod.rs` e `windows/tests.rs`: `launch_official`, mais o teste de que o backend de
  teste só toca o pacote falso.
- `crates/doppel-cli/src/context.rs`: `Context::launch_official`, que só imprime em dry-run.
- `crates/doppel-cli/src/ops/list.rs`: `list_against`.
- `app/src-tauri/src/types.rs`: `OfficialApp` e `InstanceList.official`.
- `app/src-tauri/src/service.rs`: preenche `official`, `open_official` e `official_icon`, mais 4 testes (listado à
  parte e fora do limite; estado de execução próprio; nada sem Claude; abrir só chama o backend; o ícone é o instalado,
  sem recolorir).
- `app/src-tauri/src/commands.rs` e `lib.rs`: comandos `open_official_app` e `official_icon`.
- `app/src-tauri/src/testing.rs`: o backend falso registra `launch official <path>`.

Frontend:

- `app/src/components/OfficialCard.svelte` (novo) e `InstanceGrid.svelte` (o card vem primeiro, inclusive no estado
  vazio).
- `app/src/lib/store.svelte.ts` (`official`, `officialIcon`, `ensureOfficialIcon`, `openOfficial`), `api.ts`,
  `types.ts` e `strings.ts` (seção `official`).
- `app/src/lib/mock.ts`: `official` na lista, `open_official_app`, `official_icon`, `setOfficialRunning()` e o cenário
  novo `official-running`.
- `app/src/tests/official.test.ts` (novo, 10 testes).

Docs: `README.md` e `README.pt-BR.md` (seção "The official Claude app" / "O app oficial do Claude", item em Features e
a linha do `doppel list`), `CHANGELOG.md` (Unreleased > Added), `docs/DESIGN.md` (acessibilidade) e `CLAUDE.md` (o
cenário novo do mock).

## O que falta

- [ ] Rodar todos os gates do `CLAUDE.md` no Mac. Só o macOS compila o backend do macOS; a VM nunca compilou.
- [ ] Confirmar que `cargo test --workspace` passa: ele nunca terminou na VM.
- [ ] Rodar de novo o `pnpm -C app test` numa máquina que não trave.
- [ ] Renderizar o modo forced-colors (Windows) e o "Aumentar contraste" (macOS); até agora só conferi o CSS.
- [ ] Opcional: atualizar `docs/images` com `scripts/screenshots.mjs` para o card aparecer na screenshot.
- [ ] Testar o **Open** numa build real, no macOS e no Windows. É um passo do usuário, porque abre o Claude de verdade.
- [ ] Apagar este arquivo e pedir o OK do usuário antes de abrir o PR.

## Como testar

- Gates: os seis comandos de "Quality gates" do `CLAUDE.md`.
- Só os testes novos: `pnpm -C app exec vitest run src/tests/official.test.ts` e
  `cargo test -p doppel-app official` (mais `cargo test -p doppel-core official` e, no Windows,
  `cargo test -p doppel-platform official`).
- No navegador: `pnpm -C app dev`, depois abrir:
  - `?mock=official-running`: o card com "Running";
  - `?mock=empty`: o card acima do estado vazio;
  - `?mock=claude-missing`: a tela de boas-vindas, sem card;
  - `?mock=limit`: 3/3, sem contar o oficial;
  - com `&platform=windows`: o tema Fluent.
- Nos testes, nunca abrir o Claude oficial: só o mock, o `Context::quiet()` e o backend falso.

## Perguntas para o usuário

1. Com o Claude já aberto, o botão deve continuar se chamando **Open** (hoje só a dica muda para "Brings it to the
   front") ou passar a se chamar **Show**?
2. Você prefere o `doppel list` como está (sem o oficial) ou com uma linha marcada "official"?
3. Quer a screenshot do README atualizada com o card novo neste mesmo PR?

## Estado dos gates (na VM Windows)

| Gate | Estado |
| --- | --- |
| `cargo fmt --all -- --check` | passou |
| `cargo clippy --workspace --all-targets -- -D warnings` | passou, antes do último ajuste (`list_against`), que só foi formatado |
| `cargo test --workspace` | não terminou: a VM ficou compilando |
| `pnpm -C app lint` | passou |
| `pnpm -C app check` | passou |
| `pnpm -C app test` | 113/113 na 1ª rodada; na última (só mudou um token de CSS) 12 testes estouraram o tempo e dois workers não subiram, por causa da VM travando |

Contraste medido no navegador com o mock (pior caso, sobre a cor real do card):

| Tema | Textos | "Running" | Borda da tag |
| --- | --- | --- | --- |
| Liquid Glass claro | 7.74 | 6.63 | 5.37 |
| Liquid Glass escuro | 8.2 | 7.01 | 5.39 |
| Fluent claro | 6.58 | 8.57 | 5.74 |
| Fluent escuro | 8.23 | 8.94 | 5.39 |
