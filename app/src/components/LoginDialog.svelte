<script lang="ts">
  import * as api from "../lib/api";
  import type { InstanceView, LoginPlan } from "../lib/api";
  import { errorText, useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { instance, onclose }: { instance: InstanceView; onclose: () => void } =
    $props();

  const store = useStore();
  const t = strings.login;
  const uid = $props.id();

  type Phase = "loading" | "ready" | "working" | "failed";
  let phase = $state<Phase>("loading");
  let plan = $state<LoginPlan | null>(null);
  let changed = $state(false);
  let failure = $state<string | null>(null);

  const hasOfficial = $derived(
    plan?.to_quit.some((item) => item.official) ?? false,
  );
  const quitsSomething = $derived((plan?.to_quit.length ?? 0) > 0);

  async function loadPlan() {
    try {
      plan = await api.loginPlan(instance.id);
      phase = "ready";
    } catch (e) {
      failure = errorText(api.toApiError(e));
      phase = "failed";
    }
  }

  $effect(() => {
    void loadPlan();
  });

  const pastes = $derived(plan?.mode === "paste_link");
  let link = $state("");
  let linkError = $state<string | null>(null);

  async function submitLink(event: SubmitEvent) {
    event.preventDefault();
    if (phase !== "ready") return;
    const text = link.trim();
    link = "";
    if (!/^claude:\S+$/i.test(text)) {
      linkError = t.pasteInvalid;
      return;
    }
    phase = "working";
    linkError = null;
    try {
      await api.loginPaste(instance.id, text);
      store.toast("info", t.pasteDone(instance.name));
      onclose();
      await store.refreshLists();
    } catch (e) {
      linkError = errorText(api.toApiError(e));
      phase = "ready";
    }
  }

  async function confirm() {
    if (!plan || phase !== "ready") return;
    phase = "working";
    changed = false;
    try {
      await api.loginExecute(instance.id, plan);
      store.toast("info", strings.toast.opened(instance.name));
      // A link may still have to be pasted.
      if (pastes) phase = "ready";
      else onclose();
      await store.refreshLists();
    } catch (e) {
      const error = api.toApiError(e);
      if (error.code === "plan_changed") {
        // Something else started in the meantime: show the new list and ask again.
        changed = true;
        await loadPlan();
      } else {
        failure = errorText(error);
        phase = "failed";
      }
    }
  }
</script>

<Modal
  title={t.title(instance.name)}
  {onclose}
  dismissible={phase !== "working"}
  width={480}
>
  <div class="modal-form">
    <div
      class="modal-body"
      aria-busy={phase === "loading" || phase === "working"}
    >
      {#if phase === "loading"}
        <p class="muted">
          <span class="spinner" aria-hidden="true"></span>
          {t.loading}
        </p>
      {:else if phase === "failed"}
        <p class="alert alert-error" role="alert">
          <Icon name="alert" /><span>{failure ?? t.failed}</span>
        </p>
      {:else if plan && pastes}
        <p>{t.pasteIntro(instance.name)}</p>
        <p class="muted">{t.pasteWhy}</p>
        <form class="field" onsubmit={submitLink} novalidate>
          <label for="{uid}-link">{t.pasteLabel}</label>
          <div class="paste">
            <input
              id="{uid}-link"
              class="input"
              type="password"
              bind:value={link}
              placeholder={t.pastePlaceholder}
              autocomplete="off"
              spellcheck="false"
              disabled={phase === "working"}
              aria-invalid={linkError ? "true" : undefined}
              aria-describedby="{uid}-link-msg"
              oninput={() => (linkError = null)}
            />
            <button
              type="submit"
              class="btn"
              disabled={phase === "working" || link.trim() === ""}
            >
              {t.pasteAction}
            </button>
          </div>
          <span
            id="{uid}-link-msg"
            class="hint"
            class:error-text={linkError}
            role={linkError ? "alert" : undefined}
          >
            {linkError ?? t.pasteHint}
          </span>
        </form>
      {:else if plan}
        <p>{t.intro(instance.name)}</p>

        {#if changed}
          <p class="alert alert-warn" role="alert">
            <Icon name="alert" /><span>{t.changed}</span>
          </p>
        {/if}

        {#if quitsSomething}
          <div class="list">
            <h3 id="quit-list">{t.listTitle}</h3>
            <ul aria-labelledby="quit-list">
              {#each plan.to_quit as item (item.label)}
                <li class:official={item.official}>
                  <span>{item.label}</span>
                  {#if item.official}<span class="tag">
                      {t.officialTag}
                    </span>{/if}
                </li>
              {/each}
            </ul>
          </div>
          {#if hasOfficial}
            <p class="alert alert-error" role="alert">
              <Icon name="alert" /><span>{t.official}</span>
            </p>
          {/if}
        {:else}
          <p class="muted">{t.nothing(instance.name)}</p>
        {/if}
      {/if}
    </div>
    <div class="modal-footer">
      <button
        type="button"
        class="btn"
        onclick={onclose}
        disabled={phase === "working"}
        data-autofocus
      >
        {pastes ? strings.common.close : t.cancel}
      </button>
      {#if phase === "ready" || phase === "working"}
        <button
          type="button"
          class="btn {hasOfficial ? 'btn-danger' : 'btn-primary'}"
          disabled={phase === "working"}
          onclick={confirm}
        >
          {#if phase === "working"}<span class="spinner" aria-hidden="true"
            ></span>{t.working}
          {:else}{quitsSomething ? t.quitAndOpen : t.open}{/if}
        </button>
      {/if}
    </div>
  </div>
</Modal>

<style>
  .paste {
    display: flex;
    gap: 8px;
  }
  .list ul {
    list-style: none;
    margin: 8px 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
  }
  .list li.official {
    border-color: color-mix(in srgb, var(--danger) 45%, transparent);
    background: var(--danger-soft);
    color: var(--danger-text);
    font-weight: 600;
  }
  .tag {
    margin-left: auto;
    font-size: 11px;
    font-weight: 600;
    padding: 0 7px;
    border-radius: 999px;
    border: 1px solid currentColor;
  }
</style>
