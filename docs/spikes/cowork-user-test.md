# Teste do Cowork na instância "Doppel Spike" (checklist)

Objetivo: ver se o Cowork (VM) sobe numa cópia do Claude assinada com o seu certificado Apple Development e com os
entitlements recomendados. Contexto técnico em [cowork.md](cowork.md).

A instância já foi montada em um diretório temporário (fora de `/Applications`):

- App: `$TMPDIR/doppel-spike/Doppel Spike.app`
- Dados: `$TMPDIR/doppel-spike/data` (login e a VM ficam aqui, não em `~/Library/Application Support`)

Se o diretório sumiu (reinício, limpeza do sistema), refaça com `scripts/spike/make-test-instance.sh`.

## 1. Preparar

1. Feche totalmente o Claude da empresa e o Claude Personal (Cmd+Q em cada um). O login usa o callback `claude://`,
   que vai para a instância que estiver aberta.
2. Confirme que nenhum está rodando: `pgrep -fl "Claude"` não deve listar nada de `Claude.app` nem de `Claude Personal.app`.
3. Tenha uns 3 GB livres: a imagem da VM do Cowork (cerca de 1,4 GB) é baixada para dentro da pasta de dados da instância.

## 2. Abrir e entrar

```bash
open "$TMPDIR/doppel-spike/Doppel Spike.app"
```

- Se o macOS perguntar sobre o Keychain ("Claude Safe Storage"), escolha "Sempre Permitir" (pode aparecer porque a
  assinatura é nova).
- Faça login na conta que quiser usar no teste (pode ser a pessoal). Pode ser que o navegador abra e volte para o app.

## 3. Testar o Cowork

1. Abra o Cowork na interface e inicie uma tarefa simples, por exemplo "liste os arquivos da pasta de trabalho".
2. Observe e anote:
   - A entrada do Cowork aparece normal, ou aparece como indisponível? Se aparecer a mensagem "Claude's installation appears
     to be corrupted" (ou "virtualization_entitlement_missing" nos logs), o entitlement não foi aplicado.
   - O download da imagem da VM começa e termina?
   - A VM sobe e a tarefa roda? Quanto tempo leva na primeira vez?
   - Aparece algum pedido de permissão (rede local, Documentos, Automação)? Concedeu? Persistiu ao fechar e abrir de novo?
3. Verifique onde a VM ficou:

```bash
ls -la "$TMPDIR/doppel-spike/data/vm_bundles" "$TMPDIR/doppel-spike/data/vm_bundles/claudevm.bundle" 2>&1 | head -30
cat "$TMPDIR/doppel-spike/data/vm-support-probe.json"; echo
```

Esperado: `vm_bundles` dentro da pasta de dados do spike (não em `~/Library/Application Support/Claude`), e o
`vm-support-probe.json` com `"virtSupport":"supported"`.

## 4. Opcional: duas VMs ao mesmo tempo

Com o spike ainda rodando uma tarefa no Cowork, abra o Claude da empresa e inicie o Cowork nele também. Anote se as duas
rodam, ou se alguma falha. (Não abra o Claude Personal nesse teste se o login dele já funciona bem: não é necessário.)

## 5. Coletar logs (cole o resultado de volta)

Os logs de todas as instâncias ficam numa pasta compartilhada, `~/Library/Logs/Claude`.

```bash
# arquivos de log recentes (VM, Swift, rede, main)
find ~/Library/Logs/Claude "$TMPDIR/doppel-spike/data" -name "*.log" -mmin -120 2>/dev/null | head -50

# últimas linhas do que importa (ajuste os nomes conforme aparecerem acima)
for f in ~/Library/Logs/Claude/{main,cowork_vm_swift,coworkd,vzgvisor}.log; do
  [ -f "$f" ] && { echo "=== $f"; tail -n 60 "$f"; }
done

# se o app foi morto ao abrir: o motivo vem do AMFI
log show --last 15m --predicate 'process == "amfid" OR process == "taskgated" OR eventMessage CONTAINS "Claude-bin"' --style compact | tail -n 40
```

Não cole tokens nem conteúdo de conversas. Os logs normalmente só têm caminhos e códigos.

## 6. Variantes (se der errado)

- Sem entitlements (comportamento de hoje, para comparar): `DOPPEL_SPIKE_ENTITLEMENTS=none scripts/spike/make-test-instance.sh`
  e repita os passos 2 e 3. Deve mostrar a mensagem de instalação "corrompida".
- Com hardened runtime: `DOPPEL_SPIKE_HARDENED=1 scripts/spike/make-test-instance.sh`
  (já existe uma cópia pronta em `$TMPDIR/doppel-spike-hardened/Doppel Spike.app`, mesma pasta de dados separada).
  Atenção: cada execução do script recria `$TMPDIR/doppel-spike` (a pasta de dados é mantida; apague
  `vm-support-probe.json` entre variantes).

## 7. Apagar tudo depois

1. Feche o Doppel Spike (Cmd+Q).
2. Remova a instância e os dados (o login do spike some junto):

```bash
rm -rf "$TMPDIR/doppel-spike" "$TMPDIR/doppel-spike-hardened"
```

3. Opcional: o spike registrou o esquema `claude://` ao abrir. Abra o Claude da empresa ou o Personal uma vez para ele
   voltar a ser o responsável, e confira com um login de teste, se precisar.
4. O item "Claude Safe Storage" do Keychain é o mesmo das outras instâncias; não precisa apagar nada.
