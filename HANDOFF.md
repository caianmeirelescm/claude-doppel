# HANDOFF — feature/about-cowork-note

> **Remove this file before merging.** Ele só registra o estado do trabalho para continuar em outra máquina.

## Contexto

- O Doppel for Claude tem versões para macOS e Windows. Releases publicadas: v0.2.0 (estreia no Windows) e v0.2.1
  (instruções de login no Windows corrigidas: código por e-mail, não Google). Ambas saíram pelo workflow de release
  depois de mergeadas na `main`.
- O desenvolvimento no Windows foi feito numa VM QEMU ARM64 que passou a travar. O trabalho continua no Mac.

## Objetivo desta branch

Tirar a nota sobre o Cowork ("Cowork may not run in several instances at the same time; this was not verified on
Windows.") da descrição do **About** e do texto da **tela vazia** no Windows. A ressalva é verdadeira (o Cowork
nunca foi testado no Windows), mas não pertence à descrição do produto. Ela continua nas limitações conhecidas do
Windows no README, como "não verificado".

O teste de Cowork que o usuário lembra ter feito foi no **macOS** (`docs/spikes/cowork.md`): lá o Cowork funciona
numa instância, exceto anexar pastas locais (erro de Keychain -34018).

## Feito

- `app/src/lib/strings.windows.ts`: removidos a constante `COWORK`, o override de `grid.emptyBody` e o bloco `about`.
  Sem a nota, os textos eram iguais aos de `strings.ts`, então o Windows passa a usar os textos base.
- `CHANGELOG.md`: entrada em Unreleased / Changed.

## Estado dos gates (na VM, lenta)

- `pnpm -C app lint`: passou.
- `pnpm -C app check`: 0 erros.
- `pnpm -C app test`: a execução rodou só `src/tests/versions.test.mjs` e os 2 testes falharam. É provável que tenha sido
  a lentidão da VM (o teste chama um processo filho), porque `node scripts/check-versions.mjs` passa ("all versions
  are 0.2.1"). **Rodar de novo no Mac.**
- Gates de Rust: não foram rodados (a branch não muda Rust).

## Falta

- [ ] Rodar todos os gates do CLAUDE.md no Mac e confirmar a suíte do frontend (103 testes).
- [ ] Remover este `HANDOFF.md`.
- [ ] Abrir o PR (com o OK do usuário) e mergear depois da CI. Não precisa de release própria: vai na próxima versão.

## Sessões paralelas (cada uma tem a própria branch e o próprio HANDOFF.md)

- **Card só de leitura para o Claude oficial**: o Claude oficial aparece como um card só de leitura (abrir, sem
  editar nem excluir) na grade de instâncias, no macOS e no Windows.
- **Atualização automática do Doppel**: o Doppel se atualiza sozinho (plugin updater do Tauri ou checagem da última
  release do GitHub com download e verificação do `SHA256SUMS.txt`).

## Pendências com o usuário

- Testes com contas reais no Windows ainda não feitos: fechar para a bandeja, atualização do Claude com instâncias
  abertas, Cowork em uma e em duas instâncias, fixar na barra de tarefas e reiniciar o Explorer.
- Conferir se o Claude principal do Windows não trocou de conta depois do link de login do Google.
