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

- Crie, renomeie, troque o ícone e exclua até 10 instâncias por uma interface gráfica ou pela linha de comando
  `doppel`.
- Cada instância tem a própria pasta de dados, então login, conversas e configurações nunca se misturam com os de
  outra conta.
- Ícones: presets de cores que recolorem a estrela do Claude, uma imagem sua e um badge opcional de uma ou duas
  letras.
- Exclua com ou sem o login e os dados, e restaure uma instância cujos dados você manteve.
- Um login guiado para cada instância (veja [Entrar em uma instância](#entrar-em-uma-instância)).
- O seu Claude principal aparece primeiro no grid, num card somente leitura marcado **Official app** (veja
  [O app oficial do Claude](#o-app-oficial-do-claude)).
- `doppel doctor` verifica as suas instâncias e alguns conflitos conhecidos.
- O Doppel se atualiza sozinho a partir das releases do GitHub (veja [Atualizar o Doppel](#atualizar-o-doppel)).
- Roda no macOS e no Windows 11. O Linux está no [roadmap](#roadmap).

### macOS e Windows

O Doppel funciona de um jeito diferente em cada sistema, porque os sistemas iniciam o Claude de jeitos diferentes:

|                              | macOS                                                                   | Windows 11                                                          |
| ---------------------------- | ----------------------------------------------------------------------- | ------------------------------------------------------------------- |
| Uma instância é              | uma cópia do `Claude.app` (um clone APFS, que ocupa pouco espaço)       | um atalho no menu Iniciar que inicia o Claude instalado             |
| Ela aparece em               | Aplicativos e no Dock, com nome e ícone próprios                        | no menu Iniciar e na barra de tarefas, com nome, ícone e botão próprios |
| A pasta de dados dela        | `~/Library/Application Support/Claude-<slug>`                           | `%LOCALAPPDATA%\Claude-Data\Doppel-<slug>`                          |
| Depois que o Claude atualiza | a instância se oferece para fazer o rebuild (verificação desligável)   | nada a fazer: ela sempre roda o Claude instalado                    |
| Assinatura                   | estável, para manter as permissões de privacidade entre rebuilds        | não é necessária                                                    |
| Login                        | o Doppel fecha antes os outros apps Claude                              | com um código enviado por e-mail (não com o Google)                 |
| A exclusão vai para          | a Lixeira                                                               | a Lixeira do Windows                                                |
| `doppel` no terminal         | um link em `~/.local/bin`                                               | a pasta de instalação adicionada ao `PATH` do seu usuário           |
| Importar uma cópia feita à mão | sim (`doppel adopt`)                                                  | não                                                                 |

## Requisitos

### macOS

- macOS 13 ou superior, em Apple Silicon ou Intel. As releases prontas (o instalador e o `.dmg`) são compiladas para
  Apple Silicon; em um Mac Intel, [compile do código-fonte](#compile-do-código-fonte).
- O app oficial Claude Desktop instalado (baixado em [claude.ai/download](https://claude.ai/download)).
- Espaço livre em disco para cada instância. Os clones APFS compartilham a maior parte dos dados com o original
  até que eles mudem.
- Não precisa de conta de desenvolvedor da Apple. O Doppel cria o próprio certificado local de assinatura; um
  certificado Apple Development é opcional.

### Windows

- Windows 11 (build 22000 ou superior), x64 ou ARM64. O Windows 10 não é suportado.
- O Claude Desktop instalado por [claude.ai/download](https://claude.ai/download) ou pela Microsoft Store. A instalação
  antiga do Claude, que não é um pacote do Windows, é detectada mas não é suportada.
- Sem direitos de administrador: o Doppel é instalado para o seu usuário.

## Instalação

### macOS: instalador de uma linha (recomendado)

```bash
curl -fsSL https://raw.githubusercontent.com/caianmeirelescm/claude-doppel/main/install.sh | bash
```

O script baixa a última release do GitHub, confere o checksum SHA-256 e instala o **Doppel for Claude** em
`/Applications` (ou em `~/Applications`, se você não puder escrever em `/Applications`). Ele não precisa de direitos
de administrador, se recusa a rodar enquanto o Doppel estiver aberto ou enquanto outro instalador estiver
trabalhando na mesma pasta, e só substitui um Doppel for Claude mais antigo. "Última" significa a última release
estável: uma pré-release (por exemplo `v0.3.0-rc.1`) nunca é escolhida. Defina `DOPPEL_VERSION=v0.2.0` para
instalar uma versão específica (inclusive uma pré-release) ou `DOPPEL_INSTALL_DIR=<pasta>` para escolher a pasta.

Por que isto não dispara o aviso de "desenvolvedor não identificado" do macOS: o macOS marca os arquivos baixados
por um *navegador* com um atributo de quarentena (`com.apple.quarantine`), e o Gatekeeper bloqueia um app em
quarentena que não é notarizado. O `curl` não define esse atributo, então o app abre normalmente. O app continua
com assinatura ad-hoc e sem notarização (veja o [roadmap](#roadmap)), e o checksum vem da mesma release do
arquivo, então ele protege contra um download corrompido, não contra uma release comprometida. Como em qualquer
`curl | bash`, **leia o script antes**: o [install.sh](install.sh) é curto, e você pode baixá-lo, lê-lo e rodá-lo com
`bash install.sh`.

### macOS: baixe o `.dmg`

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

   Se você prefere não confiar em um binário que não compilou, [compile do código-fonte](#compile-do-código-fonte) e
   leia o código antes.

### Windows: instalador de uma linha (recomendado)

Em uma janela do PowerShell aberta por você (não em um terminal dentro do Claude):

```powershell
irm https://raw.githubusercontent.com/caianmeirelescm/claude-doppel/main/install.ps1 | iex
```

O [install.ps1](install.ps1) baixa o instalador da última release estável para o seu PC (x64 ou ARM64), confere o
checksum SHA-256 e o executa para o seu usuário, sem direitos de administrador. Ele se recusa a rodar enquanto o Doppel
estiver aberto ou enquanto outra execução dele estiver trabalhando. `DOPPEL_VERSION` e `DOPPEL_INSTALL_DIR` funcionam
como no macOS. Como em qualquer `irm | iex`, **leia o script antes**.

### Windows: baixe o instalador

Baixe o `Doppel-for-Claude_<version>_x64-setup.exe` (ou `_arm64-setup.exe`) na página de
[Releases](https://github.com/caianmeirelescm/claude-doppel/releases) e execute-o. Um arquivo `SHA256SUMS.txt` fica ao
lado dele. O instalador **ainda não é assinado**, então o SmartScreen pode pedir confirmação (**Mais informações >
Executar assim mesmo**).

Desinstale o Doppel em **Configurações > Aplicativos**. Isso deixa as suas instâncias e os dados delas; exclua as
instâncias antes, se não as quiser.

### Compile do código-fonte

Você precisa do [rustup](https://rustup.rs) (Rust estável), do Node.js (LTS) e do [pnpm](https://pnpm.io). No Windows,
precisa também do Visual Studio Build Tools com a carga de trabalho de C++.

```bash
git clone https://github.com/caianmeirelescm/claude-doppel.git
cd claude-doppel
pnpm -C app install --frozen-lockfile
pnpm -C app sidecars                              # builds the doppel CLI and the launcher (release)
pnpm -C app tauri build --bundles app,dmg         # macOS: the app and the .dmg
pnpm -C app tauri build --bundles nsis            # Windows: the installer
```

No macOS, o resultado fica em `target/release/bundle/macos/Doppel for Claude.app` e em `target/release/bundle/dmg/`.
Copie o app para `/Applications`. Um build feito por você não vem em quarentena, então o macOS o abre sem aviso. Se a
etapa do `.dmg` parar com o erro "AppleEvent timed out" do Finder (o bundler pede ao Finder para montar o layout da
janela da imagem de disco), rode o mesmo comando com `CI=true` na frente, o que pula essa etapa cosmética. No Windows, o
instalador fica em `target/release/bundle/nsis/`.

### O comando `doppel` no terminal

A ferramenta de linha de comando é instalada junto com o app. Para usá-la em qualquer terminal, abra o app e vá em
**Settings > Terminal command**. Rode `doppel --help` para conferir que funciona.

**macOS.** Clique em **Install `doppel` command**. Isso cria um link simbólico `~/.local/bin/doppel` que aponta para a
ferramenta dentro do app (`Doppel for Claude.app/Contents/MacOS/doppel`).

- A pasta `~/.local/bin` é criada se não existir.
- Um arquivo comum chamado `doppel` ali nunca é sobrescrito. Um link que aponta para outro lugar só é substituído
  quando você escolhe **Replace the link**.
- Se `~/.local/bin` não estiver no seu `PATH`, a página mostra a linha para adicionar ao `~/.zshrc`:

  ```bash
  export PATH="$HOME/.local/bin:$PATH"
  ```

- O link acompanha o app. Se você mover ou excluir o app, instale o comando de novo.
- Clique em **Remove** para tirar o link. O Doppel só remove um link que aponta para o app (ou para nada).

**Windows.** Clique em **Add to PATH**, que adiciona a pasta de instalação ao `PATH` do seu usuário. Depois, abra um
terminal novo. Remova a pasta na mesma página antes de desinstalar o Doppel, ou a entrada (inofensiva) fica.

### Atualizar o Doppel

O Doppel for Claude se atualiza sozinho a partir das releases do GitHub. A seção **Doppel for Claude**, no topo do
**Settings**, mostra se há uma versão nova (o item Settings da barra lateral ganha um ponto, e o About também avisa;
enquanto o Claude Desktop não está instalado, a tela de boas-vindas mostra a seção no lugar dele e tem **Check for
Doppel updates**), e **Update to …** baixa o arquivo do seu sistema dessa release, confere o SHA-256 dele com o
`SHA256SUMS.txt` da release, instala e abre o Doppel de novo. As instâncias e os dados delas não são tocados e podem
ficar abertas.

- **macOS:** o app novo é descompactado ao lado do atual. O bundle identifier, a versão e a assinatura dele são
  conferidos antes de trocar os dois, e se algo falhar o app atual fica como estava. Isso funciona quando o Doppel está
  numa pasta em que você pode escrever, como a que o instalador escolheu. Uma cópia que o macOS roda de um lugar
  temporário só de leitura (App Translocation) não consegue se atualizar: mova-a para Aplicativos e abra de lá. Cada
  instância mantém o launcher com que foi construída até ser reconstruída.
- **Windows:** o instalador da versão nova roda em modo silencioso na mesma pasta e abre o Doppel no fim. Só uma cópia
  instalada (com `uninstall.exe` ao lado) se atualiza sozinha.
- **Quando ele verifica:** ao abrir, se **Check for updates when Doppel opens** estiver ligado (o padrão), e quando você
  clica em **Check for updates** no Settings ou escolhe **Doppel for Claude > Check for Updates…** na barra de menus do
  macOS. A verificação é uma requisição ao GitHub que baixa o pequeno `SHA256SUMS.txt` da
  última release (o GitHub vê o seu IP e a versão do Doppel no user agent). Nada é baixado ou instalado até você clicar
  no botão. Desligue a verificação no Settings ou com `doppel settings set check-app-updates off`.
- **Confiança:** a mesma dos instaladores: HTTPS do GitHub mais o checksum da mesma release, que protege contra um
  download corrompido, não contra uma release comprometida. Uma pré-release nunca é oferecida.
- Quando o Doppel não consegue se atualizar (um build de desenvolvimento, um Mac Intel, uma pasta em que ele não pode
  escrever), o Settings diz o motivo e aponta para a página da release. Rodar de novo o instalador de uma linha também
  atualiza o Doppel.

## Primeiro uso

1. **O Claude Desktop precisa estar instalado.** Se não estiver, o Doppel mostra uma tela de boas-vindas com um
   botão de download e continua sozinho quando o Claude for instalado. No macOS, se ele estiver em um lugar incomum,
   escolha **I installed it somewhere else...** e selecione o app.
2. **Só no macOS: configure a assinatura.** Clique em **Set up signing** (etapa do primeiro uso, também em Settings).
   Veja o que acontece:
   - O Doppel gera um certificado autoassinado chamado **Doppel Local Signing** no seu Mac e o coloca, com a chave
     privada, na sua keychain de login. A chave não é exportável e nunca sai do Mac. Nada é criado até você
     clicar no botão.
   - O macOS pede a senha de login **uma vez**, para confiar no certificado para assinatura de código.
   - Depois, toda instância é assinada com ele.

   **Por quê:** o macOS lembra cada permissão de privacidade junto com o *code requirement* do app. Com um
   certificado estável, o requirement é o mesmo depois de cada rebuild, então as permissões continuam concedidas.
   Uma assinatura ad-hoc muda a cada build, então o macOS perguntaria de novo toda vez. Os detalhes estão em
   [docs/signing.md](docs/signing.md).

   **Opcional:** use um certificado Apple Development que você já tenha (Settings > Signing > Use another
   certificate) ou `doppel signing use identity:<name-or-sha1>`. A assinatura ad-hoc existe como último recurso e
   avisa que as permissões não vão persistir. Se o macOS mostrar um aviso sobre o `codesign` usando a chave na
   primeira vez que uma instância for criada, escolha **Permitir Sempre** (*Always Allow*).

No Windows não há nada para configurar: você já pode criar instâncias.

## Uso do app

### O app oficial do Claude

O Claude que você instalou aparece primeiro no grid, marcado **Official app**, com o ícone, a versão e se está aberto.
Ele está ali para você ver todos os seus apps do Claude num só lugar e abrir ou fechar o principal, como uma instância.
**Open** abre o Claude na própria conta e nos próprios dados, como o Dock ou o menu Iniciar abririam (no macOS, `open -a`
sem argumentos; no Windows, o alias de execução do app, ou a ativação do pacote quando o alias está desligado).
Enquanto o Claude está aberto, o botão vira **Quit**, que pede para ele fechar como o próprio Sair dele faria.

O Doppel nunca edita, reconstrói, repara, assina, exclui ou troca o ícone do app oficial, nunca faz login nele e nunca
lhe passa uma pasta de dados. Ele não é uma instância: não conta para o limite de 10 instâncias e o `doppel list` não o
mostra (a versão dele aparece na coluna `BASE`). Quando o Claude não está instalado, aparece a tela de boas-vindas.

### Criar uma instância

Clique em **New instance**. Dê um nome (até 40 caracteres; ele vira o nome em Aplicativos e no Dock, no macOS, ou no
menu Iniciar, no Windows), escolha um ícone e clique em **Create instance**. Uma barra de progresso acompanha as etapas.

- **Ícone:** escolha um preset de cor, defina suas próprias cores de fundo e de estrela, ou use sua própria imagem
  PNG ou JPEG. A prévia é renderizada ao vivo. Adicione um badge opcional (uma ou duas letras ou dígitos) para
  distinguir ícones parecidos.
- **Check for Claude updates when opening** (macOS): ligado por padrão (o padrão é definido em Settings).
- **Advanced:** uma pasta separada de configurações do Claude Code para esta instância (`CLAUDE_CONFIG_DIR`). Por
  padrão, todas as instâncias compartilham `~/.claude`; esta opção dá à instância suas próprias configurações do
  Claude Code e do Cowork.

No macOS, o Doppel copia o Claude instalado, instala o launcher dele, define o nome e o ícone, assina a cópia e a
verifica. No Windows, ele cria o atalho na pasta *Claude Instances* do menu Iniciar, com o ícone da instância.

### Entrar em uma instância

O Claude conclui um login que passa pelo navegador abrindo um link `claude://`, e o sistema entrega esse link a **um**
app Claude só. O Doppel lida com isso de um jeito diferente em cada sistema.

**macOS.** Clique em **Sign in** em um card. O link vai para o app Claude que estiver aberto, por isso o Doppel primeiro
lista os apps Claude que estão rodando, pede a sua confirmação, fecha todos eles e só então abre a instância que você
escolheu. Entre com aquela conta no navegador e volte ao app. Depois disso, você pode abrir todas as suas instâncias
juntas. (`doppel login <instance>` faz o mesmo pelo terminal.) Fechar o seu app Claude principal também encerra as
sessões que estão rodando nele, incluindo o Claude Code. Salve o seu trabalho antes.

**Windows.** Um link `claude://` sempre vai para o seu Claude principal, então entre em uma instância com um **código
enviado por e-mail**:

1. Clique em **Sign in**, que abre a instância.
2. Na janela dela, digite o seu endereço de e-mail. Não use **Continuar com o Google**: esse login vai para o seu Claude
   principal. Uma conta criada com o Google também funciona, com o endereço do Gmail.
3. O Claude envia um link de login por e-mail. Abra-o. Quando o navegador perguntar se quer abrir o Claude, escolha
   **Cancelar**.
4. Nessa página, escolha entrar com um código. Digite o código mostrado na janela da instância.

O **Paste link** no card (ou `doppel login <instance> --paste`, que lê o link da entrada) entrega um link `claude://`
copiado à instância. É uma alternativa que não foi verificada com um login real. O link nunca é registrado em log nem
guardado, e o Doppel não muda nenhum handler de links registrado.

### Atualizações (macOS)

Uma cópia não se atualiza sozinha, porque o atualizador embutido do Claude não consegue substituir uma cópia
reassinada. Quando uma instância com a verificação de atualização ligada é aberta e o app Claude instalado é mais novo
que aquele a partir do qual a instância foi criada, um diálogo oferece **Update**, **Not now** ou **Skip this
version**. Update fecha a instância, faz o rebuild dela a partir do Claude instalado e a abre de novo. A janela
principal mostra *Update available* nas instâncias desatualizadas e tem o botão **Update all outdated**. A
configuração que controla a verificação fica fora do bundle do app, então desligá-la não quebra a assinatura.

No Windows, uma instância sempre roda o Claude instalado, então não há nada para atualizar. Uma atualização do Claude
pode fechar as instâncias abertas; abra-as de novo depois.

### Permissões de privacidade (macOS)

Na primeira vez que uma instância precisar de Gravação de Tela, Acessibilidade, Arquivos e Pastas e assim por
diante, o macOS pergunta, como faz com qualquer app, e lista a instância pelo nome dela. Como a assinatura é
estável, a permissão sobrevive a rebuilds, renomeações e atualizações do Claude. Um aviso do Keychain sobre "Claude
Safe Storage" pode aparecer depois de um rebuild; escolha **Permitir Sempre**.

### Renomear, editar, excluir

- **Edit** muda o nome, o ícone, o badge, a verificação de atualização e a pasta do Claude Code. Renomear muda só o
  nome exibido (e, no macOS, o nome do arquivo do app). A pasta de dados continua a mesma, então seu login é mantido.
  No macOS, o bundle id e a identidade de assinatura também continuam, então as permissões são mantidas; mudar o nome,
  o ícone ou a pasta do Claude Code faz o rebuild da instância, o que exige que ela esteja fechada. A verificação de
  atualização é a única configuração que muda sem rebuild.
- **Repair** (Windows) refaz o atalho, por exemplo depois que ele foi apagado à mão. No macOS, isso é o **Rebuild**.
- **Delete** move a instância para a Lixeira (macOS) ou para a Lixeira do Windows. Escolha se o login e a pasta de
  dados também vão. No Windows, uma instância aberta precisa ser fechada antes. Quando você mantém os dados, o Doppel
  lembra da instância: abra **New instance ▾ → Restore a deleted instance…** para trazê-la de volta com a mesma pasta
  de dados, então você continua com o login ativo (no macOS, também com o mesmo bundle id, então o macOS mantém as
  permissões de privacidade). Criar uma instância nova com o mesmo nome não reaproveita esses dados: ela ganha uma
  pasta nova, como `Claude-work-2` no macOS. **Forget** remove uma entrada dessa lista sem tocar na pasta de dados,
  que continua no disco. Se a pasta de dados sumiu ou não está disponível (um volume desmontado), a entrada só pode
  ser esquecida. Se duas entradas puderem ser confundidas, o `doppel restore` e o `doppel forget` pedem o id mostrado
  por `doppel list --kept`. O Delete só remove uma instância que é do próprio Doppel: um app ou atalho que foi
  substituído por outro é deixado em paz, com um aviso.
- **Import an existing copy** (macOS; em Settings ou no menu ao lado de **New instance**) assume uma cópia feita à mão
  do Claude (um `Claude.app` com um script wrapper e a própria pasta de dados), mantém o login e os dados dela e faz
  o rebuild com o launcher do Doppel. É o mesmo que `doppel adopt`.

## Linha de comando

Tudo o que a interface gráfica faz também está disponível como `doppel` (veja
[O comando `doppel` no terminal](#o-comando-doppel-no-terminal)). Um argumento *instance* é um id, um slug ou um nome.
No Windows, rode os comandos que mudam algo em um terminal aberto por você: eles se recusam a rodar em um terminal
dentro do Claude, porque o Windows redireciona o AppData dele.

```text
Usage: doppel [OPTIONS] <COMMAND>

Commands:
  list      List the instances with their version and status
  create    Create a new instance and build it
  edit      Change an instance (name, icon, update check, Claude config directory)
  rebuild   Rebuild instances from the installed Claude app (after Claude updates)
  delete    Delete an instance: its app and, unless kept, its data
  adopt     Import a hand-made copy of Claude as an instance and rebuild it with the launcher
  restore   Bring back an instance that was deleted with its login and data kept (see `list --kept`)
  forget    Drop the record of a deleted instance whose data was kept (the data stays on disk)
  open      Open an instance
  quit      Quit an instance
  login     Sign in to an instance: quit the other Claude apps, then open only this one
  doctor    Check instances, signatures, the signing identity and the Chrome native messaging host
  signing   Set up and choose the code-signing identity of instances
  settings  Show or change the settings
```

| Comando | O que faz |
| ------- | --------- |
| `doppel list [--json]` | Lista as instâncias com versão e status. `--json` é um formato estável para scripts. O app oficial não é uma instância e não aparece. |
| `doppel list --kept [--json]` | Lista as instâncias excluídas cujo login e dados foram mantidos e que o `doppel restore` pode trazer de volta. |
| `doppel create --name <NAME> [icon] [options]` | Cria e faz o build de uma instância. |
| `doppel edit <INSTANCE> [options]` | Renomeia ou troca o ícone de uma instância, liga ou desliga a verificação de atualização e define a pasta do Claude Code dela. |
| `doppel rebuild <INSTANCE> \| --all \| --outdated` | macOS: faz o rebuild a partir do Claude instalado; `--launch` espera a instância fechar, faz o rebuild e a abre de novo. Windows: repara o atalho. |
| `doppel delete <INSTANCE> [--keep-data] [-y]` | Move a instância (e, sem `--keep-data`, os dados) para a Lixeira. Pergunta antes, a menos que use `-y`. |
| `doppel restore <DELETED> [--name <NAME>]` | Traz de volta uma instância excluída (id, slug ou nome; use o id quando o nome for ambíguo) com a mesma pasta de dados, e faz o build. `--name` escolhe outro nome se o antigo estiver em uso. |
| `doppel forget <DELETED>` | Remove o registro de uma instância excluída. A pasta de dados não é tocada e continua no disco. |
| `doppel adopt <APP> [--name <NAME>]` | macOS: importa uma cópia do Claude feita à mão e faz o rebuild dela com o launcher. |
| `doppel open <INSTANCE>` / `doppel quit <INSTANCE>` | Abre ou fecha uma instância. |
| `doppel login <INSTANCE> [-y]` | macOS: fecha os outros apps Claude e abre só esta instância, para o login via `claude://`. Windows: abre a instância. |
| `doppel login <INSTANCE> --paste` | Windows: lê um link de login `claude://` da entrada e o entrega à instância. |
| `doppel doctor [--json]` | Verifica as instâncias, o Chrome native messaging host e conflitos conhecidos (no macOS, também as assinaturas e a identidade de assinatura). |
| `doppel signing status [--json]` | macOS: mostra o estado do certificado de assinatura. |
| `doppel signing setup [-y] [--renew]` | macOS: cria o "Doppel Local Signing" (ou repara a confiança nele). `--renew` substitui um certificado prestes a expirar. |
| `doppel signing use <doppel-local\|adhoc\|identity:X>` | macOS: escolhe a identidade. É o mesmo que `doppel settings set signing`. |
| `doppel settings get [--json]` | Mostra as configurações. |
| `doppel settings set <KEY> <VALUE>` | Chaves: `base-app-path` (um caminho ou `auto`), `signing`, `max-instances` (1 a 10), `default-update-check` e `check-app-updates` (`on`/`off`). |

`-y` é a forma curta de `--yes` (pula a confirmação).

Opções de ícone de `create` e `edit` (não podem ser combinadas): `--preset <ID>` (`white-orange`, `dark-orange`,
`blue-white`, `green-white`, `purple-white`, `red-white`, `teal-white`, `amber-dark`), ou `--bg '#RRGGBB' --star
'#RRGGBB'`, ou `--custom-icon <PNG>`. `--badge <XY>` adiciona um badge (`edit` também tem `--no-badge`). Outras
opções: `--no-update-check` (`create`) ou `--update-check on|off` (`edit`), `--claude-config-dir <DIR>` (e
`--no-claude-config-dir` no `edit`), e `--launch` no `create`.

Opções globais, aceitas por todos os comandos: `--apps-dir <DIR>` (onde as instâncias ficam; no macOS `/Applications`,
ou `~/Applications` quando você não pode escrever em `/Applications`, a mesma regra do instalador, então o app e a CLI
concordam; no Windows, uma pasta do menu Iniciar), `--data-root <DIR>`, `--launcher <FILE>` e, no macOS, `--no-register`
e `--no-amfi-smoke`. Elas existem para testes e usuários avançados. `doppel <command> --help` documenta cada comando.

Exemplos:

```bash
doppel signing setup                                  # macOS, once: create the local certificate
doppel create --name Work --preset blue-white --badge W
doppel create --name Personal --bg '#2d6a4f' --star '#ffffff' --no-update-check
doppel list
doppel login Personal                                 # macOS: quits other Claude apps, opens Personal to sign in
doppel edit Work --name "Work (Acme)"                 # keeps the login
doppel rebuild --outdated                             # macOS: after Claude updated
doppel delete Personal --keep-data -y
doppel list --kept                                    # deleted instances that can come back
doppel restore Personal                               # same login
doppel doctor --json
```

Códigos de saída: `0` sucesso, `1` falha (incluindo `doctor` encontrar verificações com falha, uma confirmação
recusada e `rebuild --all` com falhas), `2` linha de comando inválida, `3` o app Claude oficial não está instalado
(`create`, `rebuild`, `adopt`). `DOPPEL_HOME` muda a pasta do store do Doppel.

## Como funciona

Mais detalhes, com diagramas: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). As regras e os tokens da interface
estão em [docs/DESIGN.md](docs/DESIGN.md).

### No macOS

- **Uma cópia por conta.** Uma instância é uma cópia do `Claude.app` instalado com bundle identifier
  (`com.anthropic.claudefordesktop.doppel.<slug>`), nome de exibição e ícone próprios, colocada em `/Applications` (ou
  em `~/Applications`, se você não puder escrever em `/Applications`).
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

### No Windows

- **Um atalho por conta.** O Claude é um pacote do Windows, que não pode ser copiado. Uma instância é um atalho na
  pasta *Claude Instances* do menu Iniciar que roda o pequeno `doppel-launcher.exe` com o id da instância. O launcher
  inicia o Claude instalado pelo alias de execução do app, que continua o mesmo entre atualizações do Claude.
- **`--user-data-dir`.** O launcher sempre passa `--user-data-dir=%LOCALAPPDATA%\Claude-Data\Doppel-<slug>`. É o tipo de
  pasta que o Windows deixa no lugar para o pacote do Claude (outras escritas no AppData são redirecionadas para dentro
  do pacote e se perderiam se o Claude fosse desinstalado), e a que o serviço do Cowork consegue endereçar.
- **Barra de tarefas.** O Claude dá a mesma identidade de barra de tarefas a todas as janelas dele. O launcher fica
  rodando ao lado de cada instância e dá às janelas dela a identidade e o ícone da própria instância, então cada
  instância tem o próprio botão na barra de tarefas e pode ser fixada. Ele sai junto com a instância.
- **Rodando, fechar, excluir.** Uma instância está rodando enquanto o Claude segura o `lockfile` na pasta de dados
  dela. Fechar usa o Gerenciador de Reinicialização do Windows só nos processos daquela instância. Excluir recusa uma
  instância aberta e só usa a Lixeira.
- **Nada mais muda.** As instâncias não escrevem nada no registro, o Doppel nunca toca nas pastas do próprio Claude e
  nunca muda o handler de links `claude://`.

O que foi conferido no Windows, e como, está registrado em [docs/spikes/m7-windows.md](docs/spikes/m7-windows.md).

## Limitações conhecidas

### Nos dois sistemas

- **O Claude Code e o Cowork compartilham `~/.claude` por padrão.** Só o login é isolado, a menos que você defina uma
  pasta separada por instância.
- **O Claude in Chrome** registra um native messaging host, e ele aponta para o último app Claude que foi aberto. No
  macOS, `doppel doctor` mostra para qual instância ele aponta. Com várias instâncias no Windows, isso não foi
  verificado.
- **As instâncias são limitadas a 10.** O limite é ajustável de 1 a 10.

### macOS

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
- **Um aviso do Keychain pode aparecer** ("Claude Safe Storage" é compartilhado). Escolha **Permitir Sempre**.
- **As cópias não se atualizam sozinhas.** Depois que o Claude atualizar, faça o rebuild das suas instâncias (o
  diálogo de atualização ou **Update all outdated**).
- **O login via `claude://`** vai para um app de cada vez (veja [Entrar em uma instância](#entrar-em-uma-instância)).
- O aviso real de confiança do certificado local (a etapa que pede a sua senha) foi
  exercitado em keychains temporárias, mas ainda não em muitas máquinas. Por favor, conte o que você vir.

### Windows

- **Uma atualização do Claude pode fechar as instâncias abertas.** O Doppel não as reabre.
- **Continuar com o Google não entra em uma instância.** O navegador devolve o login ao seu Claude principal. Use o
  código por e-mail (veja [Entrar em uma instância](#entrar-em-uma-instância)).
- **Comandos que mudam algo se recusam a rodar em um terminal dentro do Claude**, porque o Windows redireciona o
  AppData dele.
- **O instalador ainda não é assinado**, então o SmartScreen pode pedir confirmação.
- **Não verificado:** o Cowork em uma instância (pode não rodar em várias ao mesmo tempo), o Claude in Chrome com
  várias instâncias e PCs x64 físicos (desenvolvido em ARM64; o x64 é coberto pela CI).

## Solução de problemas

### macOS

| Sintoma | O que fazer |
| ------- | ----------- |
| As permissões de privacidade são pedidas de novo depois de um rebuild | A instância foi assinada ad-hoc ou com outra identidade. Confira Settings > Signing ou `doppel signing status`. Use o Doppel Local Signing, faça o rebuild e conceda a permissão mais uma vez. |
| O ícone não mudou | Faça o rebuild da instância. Se o Dock ainda mostrar o antigo, remova o item do Dock e abra a instância de novo (o macOS guarda ícones em cache). O Doppel remove o `CFBundleIconName` para você; não o adicione de volta. |
| O Dock mostra dois ícones de uma instância depois de um rebuild | Corrigido na próxima versão (o Doppel mandava a cópia antiga para a Lixeira e o ícone fixado ia junto com ela). Remova do Dock o ícone fixado, depois clique com o botão direito no que está aberto e escolha **Opções > Manter no Dock**. |
| "Unable to find helper app" | O `CFBundleName` de uma cópia foi alterado (à mão ou por outra ferramenta). Faça o rebuild da instância com o Doppel. |
| O login foi para o app errado | Links `claude://` vão para o Claude que estiver aberto. Feche todos os apps Claude e use **Sign in** (ou `doppel login <instance>`), que fecha os outros para você. |
| Uma instância não abre depois que o Claude atualizou | Rode `doppel doctor`. Depois `doppel rebuild <instance>` (ou **Update** no app). |
| "Doppel Local Signing" não é confiável ou está ausente | Settings > Signing > **Set up signing**, ou `doppel signing setup`. O macOS pede a sua senha uma vez. |
| O certificado está prestes a expirar | `doppel signing setup --renew`. Um certificado novo tem uma identidade nova, então o macOS pergunta de novo as permissões de privacidade das suas instâncias. |
| O macOS diz que o app Doppel é de um desenvolvedor não identificado | A release ainda não é notarizada. Use o instalador de uma linha, ou vá em **Ajustes do Sistema > Privacidade e Segurança > Abrir Mesmo Assim**, ou rode `xattr -dr com.apple.quarantine "/Applications/Doppel for Claude.app"`. |
| `doppel: command not found` | Instale o comando em Settings > Terminal command e adicione `~/.local/bin` ao seu `PATH` (veja [O comando `doppel`](#o-comando-doppel-no-terminal)). |
| `Claude Desktop is not installed` (código de saída 3) | Instale-o em [claude.ai/download](https://claude.ai/download), ou defina a localização dele: `doppel settings set base-app-path /path/to/Claude.app`. |
| Um aviso do Keychain aparece | Escolha **Permitir Sempre** para que ele não se repita. |

### Windows

| Sintoma | O que fazer |
| ------- | ----------- |
| O SmartScreen bloqueia o instalador | O instalador ainda não é assinado. Escolha **Mais informações > Executar assim mesmo**, ou use o instalador de uma linha, que confere o checksum. |
| O login foi para o seu Claude principal | Confira em qual conta o seu Claude principal está. Depois entre na instância com o código por e-mail, não com o Google (veja [Entrar em uma instância](#entrar-em-uma-instância)). |
| Um comando `doppel` se recusa a rodar | Você está em um terminal dentro do Claude. Abra você mesmo o PowerShell ou o Terminal do Windows e rode o comando ali. |
| O atalho sumiu ou não abre a instância | Use **Repair** na instância (ou `doppel rebuild <instance>`). |
| As instâncias fecharam depois que o Claude atualizou | Abra-as de novo; os dados delas são mantidos. |
| `doppel` não é reconhecido | Settings > Terminal command > **Add to PATH**, depois abra um terminal novo. |
| `Claude Desktop is not installed` (código de saída 3) | Instale-o por [claude.ai/download](https://claude.ai/download) ou pela Microsoft Store. |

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
