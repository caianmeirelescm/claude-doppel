# Doppel for Claude

**Doppelgänger your Claude.**

<div align="center">

[English](README.md) | **Português (Brasil)**

</div>

Rode várias instâncias isoladas do app **Claude Desktop** lado a lado no macOS e no Windows, uma por conta (por exemplo
*Trabalho* e *Pessoal*), cada uma com login, histórico, configurações, nome e ícone próprios.

![Doppel for Claude: a tela de instâncias](docs/images/instances.png)

<p>
  <img src="docs/images/new-instance.png" alt="A janela de nova instância com o editor de ícone" width="49%">
  <img src="docs/images/settings.png" alt="A página de configurações com a assinatura e o comando de terminal" width="49%">
</p>

> As capturas de tela mostram a interface rodando com dados de exemplo inventados (o backend de mentira do
> repositório). Nenhuma conta, caminho ou certificado real aparece nelas.

## Aviso

O Doppel for Claude é uma ferramenta comunitária não oficial. Ele não tem vínculo com a Anthropic, nem é endossado
ou patrocinado por ela. "Claude" é marca registrada da Anthropic. O Doppel não redistribui o Claude: ele só trabalha
com a cópia já instalada na sua máquina, que você baixa em [claude.ai/download](https://claude.ai/download). Ele
nunca modifica esse app original.

## Recursos

- Crie, renomeie, troque o ícone, faça rebuild e exclua até 10 instâncias por uma interface gráfica ou pela linha de
  comando `doppel`.
- Cada instância tem a própria pasta de dados, então login, conversas e configurações nunca se misturam com os de
  outra conta.
- Ícones: presets de cores que recolorem a estrela do Claude, uma imagem sua e um badge opcional de uma ou duas
  letras.
- As instâncias são assinadas com uma identidade estável, então o macOS mantém as permissões de privacidade
  (Gravação de Tela, Acessibilidade, Microfone, ...) entre os rebuilds. Por padrão, o Doppel cria para isso um
  certificado autoassinado no seu Mac; não é preciso ter conta da Apple.
- Verificação opcional de atualização ao abrir uma instância: se o app oficial do Claude estiver mais novo, a
  instância se oferece para fazer o rebuild. A verificação pode ser desligada por instância.
- As cópias são feitas com clones APFS, então ocupam pouco espaço extra em disco.
- Um login guiado que fecha antes os outros apps Claude (veja [Entrar em uma instância](#entrar-em-uma-instância)).
- `doppel doctor` verifica assinaturas, a identidade de assinatura e alguns conflitos conhecidos.
- macOS e Windows 11 (veja em [Windows](#windows) o que muda). O Linux está no [roadmap](#roadmap).

## Requisitos

Para macOS; os do Windows estão em [Windows](#windows).

- macOS 13 ou superior, em Apple Silicon ou Intel.
- O app oficial Claude Desktop instalado (baixado em [claude.ai/download](https://claude.ai/download)).
- Espaço livre em disco para cada instância. Os clones APFS compartilham a maior parte dos dados com o original
  até que eles mudem.
- Não precisa de conta de desenvolvedor da Apple. O Doppel cria o próprio certificado local de assinatura; um
  certificado Apple Development é opcional.

As releases prontas (o instalador e o `.dmg`) são compiladas para Apple Silicon. Em um Mac Intel, compile a partir do código-fonte.

## Instalação

No Windows, veja [Windows](#windows). No macOS, escolha uma de três formas.

### 1. Instalador de uma linha (recomendado)

```bash
curl -fsSL https://raw.githubusercontent.com/caianmeirelescm/claude-doppel/main/install.sh | bash
```

O script baixa a última release do GitHub, confere o checksum SHA-256 e instala o **Doppel for Claude** em
`/Applications` (ou em `~/Applications`, se você não puder escrever em `/Applications`). Ele não precisa de direitos
de administrador, se recusa a rodar enquanto o Doppel estiver aberto ou enquanto outro instalador estiver
trabalhando na mesma pasta, e só substitui um Doppel for Claude mais antigo. "Última" significa a última release
estável: uma pré-release (por exemplo `v0.2.0-rc.1`) nunca é escolhida. Defina `DOPPEL_VERSION=v0.1.0` para
instalar uma versão específica (inclusive uma pré-release) ou `DOPPEL_INSTALL_DIR=<pasta>` para escolher a pasta.

Por que isto não dispara o aviso de "desenvolvedor não identificado" do macOS: o macOS marca os arquivos baixados
por um *navegador* com um atributo de quarentena (`com.apple.quarantine`), e o Gatekeeper bloqueia um app em
quarentena que não é notarizado. O `curl` não define esse atributo, então o app abre normalmente. O app continua
com assinatura ad-hoc e sem notarização (veja o [roadmap](#roadmap)), e o checksum vem da mesma release do
arquivo, então ele protege contra um download corrompido, não contra uma release comprometida. Como em qualquer
`curl | bash`, **leia o script antes**: o [install.sh](install.sh) é curto, e você pode baixá-lo, lê-lo e rodá-lo com
`bash install.sh`.

### 2. Baixe o `.dmg`

1. Baixe o `.dmg` (com nome do tipo `Doppel-for-Claude_<version>_aarch64.dmg`) na página de
   [Releases](https://github.com/caianmeirelescm/claude-doppel/releases). Um arquivo `SHA256SUMS.txt` fica ao lado
   dele.
2. Abra o `.dmg` e arraste o **Doppel for Claude** para a pasta Aplicativos.
3. Um download pelo navegador fica em quarentena e o app não é notarizado, então o macOS recusa a primeira
   abertura. Para liberar, faça uma destas duas coisas:
   - tente abrir o app, depois vá em **Ajustes do Sistema > Privacidade e Segurança** (*System Settings >
     Privacy & Security*), role até a mensagem sobre "Doppel for Claude" e escolha **Abrir Mesmo Assim** (*Open
     Anyway*) (no macOS 15 ou mais novo, clique direito > Abrir e Control-clique > Abrir não contornam mais o
     Gatekeeper); ou
   - remova o atributo de quarentena só deste app, no Terminal:

     ```bash
     xattr -dr com.apple.quarantine "/Applications/Doppel for Claude.app"
     ```

   Depois disso ele abre normalmente. Não desative o Gatekeeper do Mac inteiro para rodar este app.

   Se você prefere não confiar em um binário que não compilou, compile a partir do código-fonte (próxima seção) e
   leia o código antes.

### 3. Compile do código-fonte

Você precisa do [rustup](https://rustup.rs) (Rust estável), do Node.js (LTS) e do [pnpm](https://pnpm.io).

```bash
git clone https://github.com/caianmeirelescm/claude-doppel.git
cd claude-doppel
pnpm -C app install --frozen-lockfile
pnpm -C app sidecars                              # builds the doppel CLI and the launcher (release)
pnpm -C app tauri build --bundles app,dmg         # builds the app and the .dmg
```

O resultado fica em `target/release/bundle/macos/Doppel for Claude.app` e em
`target/release/bundle/dmg/`. Copie o app para `/Applications`. Um build feito por você não vem em quarentena, então
o macOS o abre sem aviso. Se a etapa do `.dmg` parar com o erro "AppleEvent timed out" do Finder (o
bundler pede ao Finder para montar o layout da janela da imagem de disco), rode o mesmo comando com `CI=true` na
frente, o que pula essa etapa cosmética.

### 4. Instale o comando `doppel` no terminal

Abra o app, vá em **Settings > Terminal command** e clique em **Install `doppel` command**. Isso cria um link
simbólico `~/.local/bin/doppel` que aponta para a ferramenta de linha de comando dentro do app
(`Doppel for Claude.app/Contents/MacOS/doppel`).

- A pasta `~/.local/bin` é criada se não existir.
- Um arquivo comum chamado `doppel` ali nunca é sobrescrito. Um link que aponta para outro lugar só é substituído
  quando você escolhe **Replace the link**.
- Se `~/.local/bin` não estiver no seu `PATH`, a página mostra a linha para adicionar ao `~/.zshrc`:

  ```bash
  export PATH="$HOME/.local/bin:$PATH"
  ```

- O link acompanha o app. Se você mover ou excluir o app, instale o comando de novo.
- Clique em **Remove** para tirar o link. O Doppel só remove um link que aponta para o app (ou para nada).

A ferramenta de linha de comando existe apenas dentro do app, então este botão é a única forma de instalá-la. Rode
`doppel --help` para conferir que funciona.

## Primeiro uso

1. **O Claude Desktop precisa estar instalado.** Se não estiver, o Doppel mostra uma tela de boas-vindas com um
   botão de download e continua sozinho quando o Claude aparecer em Aplicativos. Se ele estiver instalado em um
   lugar incomum, escolha **I installed it somewhere else...** e selecione o app.
2. **Configure a assinatura.** Clique em **Set up signing** (etapa do primeiro uso, também em Settings). Veja o que
   acontece:
   - O Doppel gera um certificado autoassinado chamado **Doppel Local Signing** no seu Mac e o coloca, com a chave
     privada, na sua keychain de login. A chave não é exportável e nunca sai do Mac. Nada é criado até você
     clicar no botão.
   - O macOS pede a senha de login **uma vez**, para confiar no certificado para assinatura de código.
   - Depois, toda instância é assinada com ele.
3. **Por quê:** o macOS lembra cada permissão de privacidade junto com o *code requirement* do app. Com um
   certificado estável, o requirement é o mesmo depois de cada rebuild, então as permissões continuam concedidas.
   Uma assinatura ad-hoc muda a cada build, então o macOS perguntaria de novo toda vez. Os detalhes estão em
   [docs/signing.md](docs/signing.md).
4. **Opcional:** use um certificado Apple Development que você já tenha (Settings > Signing > Use another
   certificate) ou `doppel signing use identity:<name-or-sha1>`. A assinatura ad-hoc existe como último recurso e
   avisa que as permissões não vão persistir.

Se o macOS mostrar um aviso sobre o `codesign` usando a chave na primeira vez que uma instância for criada, escolha
**Permitir Sempre** (*Always Allow*).

## Uso: interface gráfica

### Criar uma instância

Clique em **New instance**. Dê um nome (até 40 caracteres; ele vira o nome do app em Aplicativos e no Dock),
escolha um ícone e clique em **Create instance**. Uma barra de progresso acompanha o build: cópia, launcher,
Info.plist, ícone, assinatura, verificação, troca, registro.

- **Ícone:** escolha um preset de cor, defina suas próprias cores de fundo e de estrela, ou use sua própria imagem
  PNG ou JPEG. A prévia é renderizada ao vivo. Adicione um badge opcional (uma ou duas letras ou dígitos) para
  distinguir ícones parecidos.
- **Check for Claude updates when opening:** ligado por padrão (o padrão é definido em Settings).
- **Advanced:** uma pasta separada de configurações do Claude Code para esta instância (`CLAUDE_CONFIG_DIR`). Por
  padrão, todas as instâncias compartilham `~/.claude`; esta opção dá à instância suas próprias configurações do
  Claude Code e do Cowork.

### Entrar em uma instância

Clique em **Sign in** em um card. O Claude conclui um login abrindo um link `claude://`, e o macOS entrega esse link
a **um** app Claude só: o que estiver aberto. Por isso o Doppel primeiro lista os apps Claude que estão rodando,
pede a sua confirmação, fecha todos eles e só então abre a instância que você escolheu. Entre com aquela conta no
navegador e volte ao app. Depois disso, você pode abrir todas as suas instâncias juntas. (`doppel login <instance>`
faz o mesmo pelo terminal.)

Fechar o seu app Claude principal também encerra as sessões que estão rodando nele, incluindo o Claude Code. Salve o
seu trabalho antes.

### Permissões de privacidade

Na primeira vez que uma instância precisar de Gravação de Tela, Acessibilidade, Arquivos e Pastas e assim por
diante, o macOS pergunta, como faz com qualquer app, e lista a instância pelo nome dela. Como a assinatura é
estável, a permissão sobrevive a rebuilds, renomeações e atualizações do Claude. Um aviso do Keychain sobre "Claude
Safe Storage" pode aparecer depois de um rebuild; escolha **Permitir Sempre**.

### Atualizações

Quando uma instância com a verificação de atualização ligada é aberta e o app Claude instalado é mais novo que
aquele a partir do qual a instância foi criada, um diálogo oferece **Update**, **Not now** ou **Skip this
version**. Update fecha a instância, faz o rebuild dela a partir do Claude instalado e a abre de novo. A janela
principal mostra *Update available* nas instâncias desatualizadas e tem o botão **Update all outdated**. A
configuração que controla a verificação fica fora do bundle do app, então desligá-la não quebra a assinatura.

### Renomear, editar, excluir

- **Edit** muda o nome, o ícone, o badge, a verificação de atualização e a pasta do Claude Code. Renomear muda só o
  nome exibido e o nome do arquivo do app. A pasta de dados, o bundle id e a identidade de assinatura continuam os
  mesmos, então seu login e suas permissões são mantidos. Mudar o nome, o ícone ou a pasta do Claude Code faz o
  rebuild da instância (a pasta também é gravada no app), o que exige que ela esteja fechada. A verificação de
  atualização é a única configuração que muda sem rebuild.
- **Delete** move o app para a Lixeira. Escolha se o login e a pasta de dados também vão para a Lixeira. Quando você
  mantém os dados, o Doppel lembra da instância: abra **New instance ▾ → Restore a deleted instance…** para trazê-la
  de volta com o mesmo bundle id e a mesma pasta de dados, então você continua com o login ativo e o macOS mantém as
  permissões de privacidade. (Criar uma instância nova com o mesmo nome não reaproveita esses dados: ela ganha uma
  pasta nova, como `Claude-work-2`.) **Forget** remove uma entrada dessa lista sem tocar na pasta de dados, que
  continua no disco. Se a pasta de dados sumiu ou não está disponível (um volume desmontado), a entrada só pode ser
  esquecida. Se duas entradas puderem ser confundidas, o `doppel restore` e o `doppel forget` pedem o id mostrado
  por `doppel list --kept`. O Delete só move um app para a Lixeira quando ele é da própria instância: um app que foi
  movido e substituído por outro é deixado em paz, com um aviso.
- **Import an existing copy** (em Settings ou no menu ao lado de **New instance**) assume uma cópia feita à mão do
  Claude (um `Claude.app` com um script wrapper e a própria pasta de dados), mantém o login e os dados dela e faz
  o rebuild com o launcher do Doppel. É o mesmo que `doppel adopt`.

## Uso: linha de comando

Tudo o que a interface gráfica faz também está disponível como `doppel` (veja
[Instalação](#4-instale-o-comando-doppel-no-terminal)). Um argumento *instance* é um id, um slug ou um nome.

```text
Usage: doppel [OPTIONS] <COMMAND>

Commands:
  list      List the instances with their version and status
  create    Create a new instance and build it
  edit      Change an instance (name, icon, update check, Claude config directory)
  rebuild   Rebuild instances from the installed Claude app (after Claude updates)
  delete    Delete an instance: its app and, unless kept, its data
  restore   Bring back an instance that was deleted with its login and data kept (see `list --kept`)
  forget    Drop the record of a deleted instance whose data was kept (the data stays on disk)
  adopt     Import a hand-made copy of Claude as an instance and rebuild it with the launcher
  open      Open an instance
  quit      Quit an instance
  login     Sign in to an instance: quit the other Claude apps, then open only this one
  doctor    Check instances, signatures, the signing identity and the Chrome native messaging host
  signing   Set up and choose the code-signing identity of instances
  settings  Show or change the settings
```

| Comando | O que faz |
| ------- | --------- |
| `doppel list [--json]` | Lista as instâncias com versão e status. `--json` é um formato estável para scripts. |
| `doppel list --kept [--json]` | Lista as instâncias excluídas cujo login e dados foram mantidos e que o `doppel restore` pode trazer de volta. |
| `doppel create --name <NAME> [icon] [options]` | Cria e faz o build de uma instância. |
| `doppel edit <INSTANCE> [options]` | Renomeia ou troca o ícone de uma instância, liga ou desliga a verificação de atualização e define a pasta do Claude Code dela. |
| `doppel rebuild <INSTANCE> \| --all \| --outdated` | Faz o rebuild a partir do Claude instalado. `--launch` espera a instância fechar, faz o rebuild e a abre de novo. |
| `doppel delete <INSTANCE> [--keep-data] [-y]` | Move o app (e, sem `--keep-data`, os dados) para a Lixeira. Pergunta antes, a menos que use `-y`. |
| `doppel restore <DELETED> [--name <NAME>]` | Traz de volta uma instância excluída (id, slug ou nome; use o id quando o nome for ambíguo) com o mesmo bundle id e a mesma pasta de dados, e faz o build. `--name` escolhe outro nome se o antigo estiver em uso. |
| `doppel forget <DELETED>` | Remove o registro de uma instância excluída. A pasta de dados não é tocada e continua no disco. |
| `doppel adopt <APP> [--name <NAME>]` | Importa uma cópia do Claude feita à mão e faz o rebuild dela com o launcher. |
| `doppel open <INSTANCE>` / `doppel quit <INSTANCE>` | Abre ou fecha uma instância. |
| `doppel login <INSTANCE> [-y]` | Fecha os outros apps Claude e abre só esta instância, para o login via `claude://`. |
| `doppel doctor [--json]` | Verifica instâncias, assinaturas, a identidade de assinatura e o Chrome native messaging host. |
| `doppel signing status [--json]` | Mostra o estado do certificado de assinatura. |
| `doppel signing setup [-y] [--renew]` | Cria o "Doppel Local Signing" (ou repara a confiança nele). `--renew` substitui um certificado prestes a expirar. |
| `doppel signing use <doppel-local\|adhoc\|identity:X>` | Escolhe a identidade. É o mesmo que `doppel settings set signing`. |
| `doppel settings get [--json]` | Mostra as configurações. |
| `doppel settings set <KEY> <VALUE>` | Chaves: `base-app-path` (um caminho ou `auto`), `signing`, `max-instances` (1 a 10), `default-update-check` (`on`/`off`). |

`-y` é a forma curta de `--yes` (pula a confirmação).

Opções de ícone de `create` e `edit` (não podem ser combinadas): `--preset <ID>` (`white-orange`, `dark-orange`,
`blue-white`, `green-white`, `purple-white`, `red-white`, `teal-white`, `amber-dark`), ou `--bg '#RRGGBB' --star
'#RRGGBB'`, ou `--custom-icon <PNG>`. `--badge <XY>` adiciona um badge (`edit` também tem `--no-badge`). Outras
opções: `--no-update-check` (`create`) ou `--update-check on|off` (`edit`), `--claude-config-dir <DIR>` (e
`--no-claude-config-dir` no `edit`), e `--launch` no `create`.

Opções globais, aceitas por todos os comandos: `--apps-dir <DIR>` (onde os apps das instâncias ficam; padrão
`/Applications`, ou `~/Applications` quando você não pode escrever em `/Applications`, a mesma regra do instalador,
então o app e a CLI concordam), `--data-root <DIR>`, `--launcher <FILE>`, `--no-register` e `--no-amfi-smoke`. Elas existem para
testes e usuários avançados. `doppel <command> --help` documenta cada comando.

Exemplos:

```bash
doppel signing setup                                  # once: create the local certificate
doppel create --name Work --preset blue-white --badge W
doppel create --name Personal --bg '#2d6a4f' --star '#ffffff' --no-update-check
doppel list
doppel login Personal                                 # quits other Claude apps, opens Personal to sign in
doppel edit Work --name "Work (Acme)"                 # keeps login and permissions
doppel rebuild --outdated                             # after Claude updated
doppel delete Personal --keep-data -y
doppel list --kept                                    # deleted instances that can come back
doppel restore Personal                               # same login, same permissions
doppel doctor --json
```

Códigos de saída: `0` sucesso, `1` falha (incluindo `doctor` encontrar verificações com falha, uma confirmação
recusada e `rebuild --all` com falhas), `2` linha de comando inválida, `3` o app Claude oficial não está instalado
(`create`, `rebuild`, `adopt`). `DOPPEL_HOME` muda a pasta do store do Doppel.

## Windows

No Windows, uma instância é um **atalho** que inicia o Claude instalado com uma pasta de dados própria. Nada é copiado,
assinado ou reconstruído, então toda instância sempre roda a versão do Claude que você tem instalada.

Você precisa do **Windows 11** (x64 ou ARM64) e do Claude Desktop instalado por
[claude.ai/download](https://claude.ai/download) ou pela Microsoft Store. A instalação antiga do Claude, que não é um
pacote do Windows, é detectada mas não é suportada. Em uma janela do PowerShell aberta por você (não dentro do Claude):

```powershell
irm https://raw.githubusercontent.com/caianmeirelescm/claude-doppel/main/install.ps1 | iex
```

O [install.ps1](install.ps1) baixa o instalador da última release estável, confere o checksum SHA-256 e o executa para o
seu usuário, sem direitos de administrador. Ele se recusa a rodar enquanto o Doppel estiver aberto. `DOPPEL_VERSION` e
`DOPPEL_INSTALL_DIR` funcionam como no macOS. **Leia o script antes.** Você também pode baixar o `-setup.exe` na página
de [Releases](https://github.com/caianmeirelescm/claude-doppel/releases). O instalador **ainda não é assinado**, então o
SmartScreen pode pedir confirmação (**Mais informações > Executar assim mesmo**). Para compilar do código-fonte, use
`pnpm -C app sidecars` e `pnpm -C app tauri build --bundles nsis`.

O que muda em relação ao macOS:

- **Onde ficam as coisas.** Atalhos: menu Iniciar, pasta *Claude Instances*. Dados:
  `%LOCALAPPDATA%\Claude-Data\Doppel-<slug>`. Desinstalar o Doppel deixa as instâncias e os dados delas; exclua as
  instâncias antes, se não as quiser.
- **Login.** Clique em **Sign in**, que abre a instância, e entre com o **código enviado por e-mail**. Um login que
  termina no navegador (Google, por exemplo) devolve um link `claude://`, e o Windows o entrega ao seu Claude principal:
  copie esse link em vez de abri-lo e use **Paste link** (ou `doppel login <instance> --paste`, que o lê da entrada). O
  Doppel não muda nenhum handler de links registrado.
- **Barra de tarefas.** Cada instância tem o próprio botão. O pequeno `doppel-launcher.exe` fica rodando com ela para
  isso.
- **Terminal.** **Settings > Terminal command > Add to PATH** adiciona a pasta de instalação ao `PATH` do seu usuário.
  Remova-a ali antes de desinstalar, ou a entrada (inofensiva) fica.
- Não há assinatura, verificação de atualização, **Rebuild** (vira **Repair**, que refaz o atalho) nem importação. A
  exclusão usa a Lixeira.

Limitações conhecidas no Windows: uma atualização do Claude pode fechar as instâncias abertas; o Doppel não
as reabre. Comandos que mudam algo se recusam a rodar em um terminal dentro do Claude, porque o Windows redireciona o
AppData dele. **Não verificado:** o Cowork em uma instância (pode não rodar em várias ao mesmo tempo), o Claude in Chrome
com várias instâncias e PCs x64 físicos (desenvolvido em ARM64; o x64 é coberto pela CI). O que foi conferido está em
[docs/spikes/m7-windows.md](docs/spikes/m7-windows.md).

## Como funciona

Esta seção descreve o macOS; para o Windows veja [Windows](#windows) e [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

- **Uma cópia por conta.** Uma instância é uma cópia do `Claude.app` instalado com bundle identifier
  (`com.anthropic.claudefordesktop.doppel.<slug>`), nome de exibição e ícone próprios, colocada em `/Applications` (ou em `~/Applications`, se você não puder escrever em `/Applications`).
- **`--user-data-dir`.** O Electron guarda todos os seus dados em uma pasta. A instância inicia o Claude com
  `--user-data-dir=~/Library/Application Support/Claude-<slug>`, então cada conta tem seu próprio login, conversas e
  configurações. O nome da pasta e o bundle id nunca mudam depois da criação, mesmo que você renomeie a instância.
- **Cópia por clone.** A cópia usa `clonefile` (copy-on-write do APFS), então é quase instantânea e compartilha
  blocos de disco com o original.
- **Launcher.** O Doppel renomeia o executável real `Contents/MacOS/Claude` para `Claude-bin` e instala no lugar
  dele um pequeno launcher compilado (não um script). Ao abrir, o launcher lê qual instância ele é, opcionalmente
  compara a versão do Claude instalado com a versão a partir da qual a instância foi criada e então faz `exec` do
  `Claude-bin` com a pasta de dados. Se algo estiver faltando, ele simplesmente abre a instância: nunca bloqueia
  você.
- **Assinatura e permissões (TCC).** O macOS associa uma permissão de privacidade ao code requirement do processo
  assinado. O bundle e o processo real (`Claude-bin`) precisam ter a mesma identidade e o mesmo identificador, e a
  identidade precisa ser estável. O Doppel assina nesta ordem: o bundle inteiro, depois o `Claude-bin` com o bundle
  identifier, depois o bundle de novo, e verifica se o `Claude-bin` satisfaz o designated requirement do bundle
  antes de substituir o app antigo. O hardened runtime não é ativado, então JIT e microfone funcionam sem
  entitlements extras.
- **Nunca mexa no `CFBundleName`.** O Electron o usa para encontrar seus helper apps; mudá-lo quebra o app com
  "Unable to find helper app". O Doppel muda apenas `CFBundleIdentifier` e `CFBundleDisplayName`, adiciona uma
  chave `DoppelInstanceId` e remove `CFBundleIconName` para que o `.icns` personalizado apareça no lugar do que está
  no `Assets.car`.
- **Entitlements e Cowork.** O Cowork precisa do entitlement `com.apple.security.virtualization`. O Doppel lê os
  entitlements do Claude instalado e os reaplica, menos as chaves ligadas ao time de desenvolvedor da Anthropic
  (elas fazem o macOS matar um app reassinado). Veja [docs/spikes/cowork.md](docs/spikes/cowork.md) para o método e
  o que foi e o que não foi verificado.
- **A configuração fica fora do bundle.** Nomes, ícones e a opção de verificação de atualização estão em
  `~/Library/Application Support/Doppel/instances.json`, então mudar uma opção nunca invalida uma assinatura.

Mais detalhes, com diagramas: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). As regras e os tokens da interface
estão em [docs/DESIGN.md](docs/DESIGN.md).

## Limitações conhecidas

- **As instâncias não conseguem vincular este computador a uma sessão do Claude**, então **pastas locais não podem
  ser anexadas** ao Cowork e às sessões da nova experiência em uma instância (o Claude mostra *"This session
  couldn't be linked to a computer"*). Para identificar o Mac, o Claude guarda uma chave presa ao hardware em um
  grupo de acesso do Keychain que só o time da Anthropic pode assinar (`keychain-access-groups`). O macOS recusa
  abrir uma cópia reassinada que o declare, então o Doppel o remove, e a leitura da chave falha com
  `errSecMissingEntitlement` (-34018). Todo o resto do Cowork que não precisa do vínculo funciona: a verificação de
  suporte à VM passa (`virtSupport: supported`), e conversas, projetos, artifacts e upload de arquivos funcionam.
  Alternativa: anexe os arquivos à conversa, ou use pastas locais a partir do app oficial do Claude. Verificado no
  Claude 18.19841.0; veja [docs/spikes/cowork.md](docs/spikes/cowork.md).
- **O Cowork baixa a imagem de VM dele uma vez por instância** (cerca de 1,4 GB cada), porque a imagem fica na
  pasta de dados da instância. Pela leitura do código, duas instâncias deveriam conseguir rodar duas VMs ao mesmo
  tempo, mas isso não foi testado.
- **Os logs são compartilhados.** Todas as instâncias escrevem em `~/Library/Logs/Claude`, porque o Claude só move a
  pasta de dados. Tenha isso em mente ao ler ou enviar logs.
- **O Claude in Chrome** registra um native messaging host, e ele aponta para o último app Claude que foi aberto.
  `doppel doctor` mostra para qual instância ele aponta.
- **Um aviso do Keychain pode aparecer** ("Claude Safe Storage" é compartilhado). Escolha **Permitir Sempre**.
- **As cópias não se atualizam sozinhas.** O atualizador embutido do Claude não consegue substituir uma cópia
  reassinada, então, depois que o Claude atualizar, faça o rebuild das suas instâncias (o diálogo de atualização ou
  **Update all outdated**).
- **O Claude Code e o Cowork compartilham `~/.claude` por padrão.** Só o login é isolado, a menos que você defina uma
  pasta separada por instância.
- **O login via `claude://`** vai para um app de cada vez (veja [Entrar em uma instância](#entrar-em-uma-instância)).
- **As instâncias são limitadas a 10.** O limite é ajustável de 1 a 10.
- O aviso real de confiança do certificado local (a etapa que pede a sua senha) foi
  exercitado em keychains temporárias, mas ainda não em muitas máquinas. Por favor, conte o que você vir.

## Solução de problemas

| Sintoma | O que fazer |
| ------- | ----------- |
| As permissões de privacidade são pedidas de novo depois de um rebuild | A instância foi assinada ad-hoc ou com outra identidade. Confira Settings > Signing ou `doppel signing status`. Use o Doppel Local Signing, faça o rebuild e conceda a permissão mais uma vez. |
| O ícone não mudou | Faça o rebuild da instância. Se o Dock ainda mostrar o antigo, remova o item do Dock e abra a instância de novo (o macOS guarda ícones em cache). O Doppel remove o `CFBundleIconName` para você; não o adicione de volta. |
| "Unable to find helper app" | O `CFBundleName` de uma cópia foi alterado (à mão ou por outra ferramenta). Faça o rebuild da instância com o Doppel. |
| O login foi para o app errado | Links `claude://` vão para o Claude que estiver aberto. Feche todos os apps Claude e use **Sign in** (ou `doppel login <instance>`), que fecha os outros para você. |
| Uma instância não abre depois que o Claude atualizou | Rode `doppel doctor`. Depois `doppel rebuild <instance>` (ou **Update** no app). |
| "Doppel Local Signing" não é confiável ou está ausente | Settings > Signing > **Set up signing**, ou `doppel signing setup`. O macOS pede a sua senha uma vez. |
| O certificado está prestes a expirar | `doppel signing setup --renew`. Um certificado novo tem uma identidade nova, então o macOS pergunta de novo as permissões de privacidade das suas instâncias. |
| O macOS diz que o app Doppel é de um desenvolvedor não identificado | A release ainda não é notarizada. Use o instalador de uma linha, ou vá em **Ajustes do Sistema > Privacidade e Segurança > Abrir Mesmo Assim**, ou rode `xattr -dr com.apple.quarantine "/Applications/Doppel for Claude.app"`. |
| `doppel: command not found` | Instale o comando em Settings > Terminal command e adicione `~/.local/bin` ao seu `PATH` (veja [Instalação](#4-instale-o-comando-doppel-no-terminal)). |
| `Claude Desktop is not installed` (código de saída 3) | Instale-o em [claude.ai/download](https://claude.ai/download), ou defina a localização dele: `doppel settings set base-app-path /path/to/Claude.app`. |
| Um aviso do Keychain aparece | Escolha **Permitir Sempre** para que ele não se repita. |

## Roadmap

- **Linux:** suporte ao [Claude Desktop for Linux (beta)](https://code.claude.com/docs/en/desktop-linux) oficial
  (`.deb`, Ubuntu/Debian), com um launcher `.desktop` por instância. Precisa de um spike antes; veja
  [docs/PORTING.md](docs/PORTING.md#linux).
- **Releases assinadas:** Developer ID e notarização no macOS e um instalador assinado no Windows, para que os avisos da
  primeira abertura desapareçam.
- Isolamento por instância das configurações do Claude Code e do Cowork como uma opção mais visível.

## Contribuir

Issues e pull requests são bem-vindos. Veja [CONTRIBUTING.md](CONTRIBUTING.md) para a configuração de
desenvolvimento, as verificações que precisam passar e as regras de segurança dos testes. Relate problemas de
segurança em particular, como descrito em [SECURITY.md](SECURITY.md). As mudanças estão listadas em
[CHANGELOG.md](CHANGELOG.md).

## Licença

[MIT](LICENSE)

## Créditos

- A abordagem para macOS se baseia no artigo de Rafael Pazini
  [Claude Desktop com duas contas no macOS: como rodar pessoal e empresa lado a lado](https://dev.to/rflpazini/claude-desktop-com-duas-contas-no-macos-como-rodar-pessoal-e-empresa-lado-a-lado-5aik).
- Feito com [Tauri](https://tauri.app), [Svelte](https://svelte.dev) e Rust.
