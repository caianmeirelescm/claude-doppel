<script lang="ts">
  import * as api from "../lib/api";
  import type { EditInstanceRequest, IconSpec, InstanceView } from "../lib/api";
  import { fromSpec, type IconDraft, sameColor, toSpec } from "../lib/icon";
  import { errorText, useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import { badgeError, nameError } from "../lib/validate";
  import IconEditor from "./IconEditor.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import ProgressBar from "./ProgressBar.svelte";
  import Toggle from "./Toggle.svelte";

  let {
    mode,
    instance,
    onclose,
  }: {
    mode: "create" | "edit";
    instance?: InstanceView;
    onclose: () => void;
  } = $props();

  const store = useStore();
  const t = strings.form;
  const uid = $props.id();

  // The form edits a copy; nothing reaches the backend until Save.
  const initial = untrackedInitial();
  let name = $state(initial.name);
  let draft = $state<IconDraft>(initial.draft);
  let updateCheck = $state(initial.updateCheck);
  let configDir = $state(initial.configDir);
  let touched = $state(false);
  let nothingChanged = $state(false);
  let imageMissing = $state(false);

  function untrackedInitial() {
    return {
      name: instance?.name ?? "",
      draft: fromSpec(instance?.icon),
      updateCheck:
        instance?.update_check ?? store.settings?.default_update_check ?? true,
      configDir: instance?.claude_config_dir ?? "",
    };
  }

  const build = $derived(
    store.build &&
      (store.build.kind === "create" || store.build.kind === "edit")
      ? store.build
      : null,
  );
  const busy = $derived(build?.running === true);
  const failure = $derived(build && !build.running ? build.error : null);

  // `invalid` errors that talk about the icon go under the editor, the others under the name.
  const iconFailure = $derived(
    failure?.code === "invalid" && /badge|icon|image/i.test(failure.message)
      ? errorText(failure)
      : null,
  );
  const nameFailure = $derived(
    failure?.code === "invalid" && !iconFailure ? errorText(failure) : null,
  );
  const otherFailure = $derived(
    failure && failure.code !== "invalid" ? errorText(failure) : null,
  );

  const clientNameError = $derived(nameError(name));
  const shownNameError = $derived(
    (touched ? clientNameError : null) ?? nameFailure,
  );
  const blocked = $derived(
    mode === "create"
      ? store.status?.can_create !== true
      : store.status?.base == null,
  );

  function sameIcon(a: IconSpec, b: IconSpec): boolean {
    if ((a.badge ?? "") !== (b.badge ?? "")) return false;
    if (a.type === "custom" && b.type === "custom")
      return a.png_path === b.png_path;
    if (a.type === "preset" && b.type === "preset")
      return sameColor(a.bg, b.bg) && sameColor(a.star, b.star);
    return false;
  }

  /** Only the fields that changed: the backend refuses an edit that changes nothing. */
  function changes(current: InstanceView, icon: IconSpec): EditInstanceRequest {
    const req: EditInstanceRequest = {};
    if (name.trim() !== current.name) req.name = name.trim();
    if (!sameIcon(icon, current.icon)) req.icon = icon;
    if (updateCheck !== current.update_check) req.update_check = updateCheck;
    const dir = configDir.trim();
    const before = current.claude_config_dir ?? "";
    if (dir !== before)
      req.claude_config_dir = dir
        ? { action: "set", path: dir }
        : { action: "clear" };
    return req;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy || blocked) return;
    touched = true;
    nothingChanged = false;
    imageMissing = false;
    store.clearBuild();
    const icon = toSpec(draft);
    if (!icon) {
      imageMissing = true;
      return;
    }
    if (clientNameError || badgeError(draft.badge)) return;

    let result: unknown;
    if (mode === "create") {
      result = await store.createInstance({
        name: name.trim(),
        icon,
        update_check: updateCheck,
        claude_config_dir: configDir.trim() || undefined,
      });
    } else if (instance) {
      const req = changes(instance, icon);
      if (Object.keys(req).length === 0) {
        nothingChanged = true;
        return;
      }
      result = await store.editInstance(instance, req);
    }
    if (result) onclose();
  }

  async function retry() {
    const result = await build?.retry?.();
    if (result) onclose();
  }

  async function chooseFolder() {
    const path = await api.pickFolder().catch(() => null);
    if (path) configDir = path;
  }

  function close() {
    if (busy) return;
    store.clearBuild();
    onclose();
  }
</script>

<Modal
  title={mode === "create" ? t.createTitle : t.editTitle(instance?.name ?? "")}
  onclose={close}
  dismissible={!busy}
  width={600}
>
  <form class="modal-form" onsubmit={submit} novalidate>
    <div class="modal-body">
      <fieldset class="body" disabled={busy}>
        {#if blocked && store.status?.base == null}
          <p class="alert alert-warn" role="alert">
            <Icon name="alert" /><span>{strings.banner.claudeMissing}</span>
          </p>
        {/if}

        <div class="field">
          <label for="{uid}-name">{t.nameLabel}</label>
          <input
            id="{uid}-name"
            class="input"
            bind:value={name}
            placeholder={t.namePlaceholder}
            autocomplete="off"
            spellcheck="false"
            data-autofocus
            aria-invalid={shownNameError ? "true" : undefined}
            aria-describedby="{uid}-name-msg"
            onblur={() => (touched = true)}
            oninput={() => (nothingChanged = false)}
          />
          <span
            id="{uid}-name-msg"
            class="hint"
            class:error-text={shownNameError}
            role={shownNameError ? "alert" : undefined}
          >
            {shownNameError ?? t.nameHint}
          </span>
        </div>

        <IconEditor
          bind:draft
          disabled={busy}
          error={iconFailure ?? (imageMissing ? t.imageMissing : null)}
        />

        {#if !store.shortcut}
          <Toggle
            bind:checked={updateCheck}
            label={t.updateCheck}
            hint={t.updateCheckHint}
            disabled={busy}
          />
        {/if}

        <details class="advanced" open={configDir !== ""}>
          <summary>{t.advanced}</summary>
          <div class="field">
            <label for="{uid}-dir">{t.configDir}</label>
            <div class="row">
              <input
                id="{uid}-dir"
                class="input"
                bind:value={configDir}
                placeholder={t.configDirPlaceholder}
                autocomplete="off"
                spellcheck="false"
                aria-describedby="{uid}-dir-hint"
              />
              <button type="button" class="btn" onclick={chooseFolder}>
                <Icon name="folder" size={14} />{strings.common.choose}
              </button>
            </div>
            <span id="{uid}-dir-hint" class="hint">{t.configDirHint}</span>
          </div>
        </details>

        {#if busy}
          <ProgressBar progress={build?.progress ?? null} label={t.building} />
        {/if}

        {#if otherFailure}
          <div class="alert alert-error" role="alert">
            <Icon name="alert" />
            <span class="grow">{otherFailure}</span>
            <button type="button" class="btn" onclick={retry}>
              {strings.common.retry}
            </button>
          </div>
        {/if}
        {#if nothingChanged}
          <p class="hint" role="status">{t.nothingToChange}</p>
        {/if}
      </fieldset>
    </div>

    <div class="modal-footer">
      <button type="button" class="btn" onclick={close} disabled={busy}>
        {strings.common.cancel}
      </button>
      <button type="submit" class="btn btn-primary" disabled={busy || blocked}>
        {#if busy}<span class="spinner" aria-hidden="true"></span>{t.building}
        {:else}{mode === "create" ? t.create : t.saveChanges}{/if}
      </button>
    </div>
  </form>
</Modal>

<style>
  .body {
    display: flex;
    flex-direction: column;
    gap: 16px;
    border: 0;
    margin: 0;
    padding: 0;
    min-width: 0;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .advanced summary {
    cursor: pointer;
    font-weight: 600;
    margin-bottom: 8px;
    color: var(--text-2);
  }
  .grow {
    flex: 1;
  }
</style>
