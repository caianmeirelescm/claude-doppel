<script lang="ts">
  import type { LocalSigningState } from "../lib/api";
  import { useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import Icon from "./Icon.svelte";

  const store = useStore();
  const t = strings.signingSetup;

  const local = $derived<LocalSigningState>(
    store.status?.signing.local ?? { state: "missing" },
  );
  const expired = $derived(local.state === "expiring" && local.days_left <= 0);
  /** The certificate cannot be used until the setup runs. */
  const needsSetup = $derived(
    local.state === "missing" || local.state === "untrusted" || expired,
  );
  const expiring = $derived(local.state === "expiring" && !expired);

  const statusText = $derived.by(() => {
    switch (local.state) {
      case "missing":
        return t.notSetUp;
      case "untrusted":
        return t.needsTrust;
      case "expiring":
        return expired ? t.expired : t.expiresOn(local.expires ?? "soon");
      case "present":
        return local.expires ? t.readyUntil(local.expires) : t.ready;
    }
  });
  const kind = $derived(
    local.state === "present" ? "ok" : needsSetup ? "bad" : "warn",
  );
  const explanation = $derived(
    local.state === "untrusted"
      ? t.explainTrust
      : local.state === "expiring"
        ? t.explainRenew
        : t.explain,
  );

  // An expired certificate cannot be trusted again: the setup has to replace it.
  const renew = $derived(local.state === "expiring");
</script>

<div class="signing-setup" data-state={local.state}>
  <p class="status" data-kind={kind} role="status">
    <span class="dot" aria-hidden="true"></span>
    <strong>{t.heading}:</strong>
    <span>{statusText}</span>
  </p>

  {#if needsSetup || expiring}
    <p class="muted explain">{explanation}</p>
    <p class="hint">{t.passwordNote}</p>
    <div class="buttons">
      <button
        type="button"
        class={needsSetup ? "btn btn-primary" : "btn"}
        disabled={store.signingBusy || store.busy}
        onclick={() => store.setupSigning(renew)}
      >
        {#if store.signingBusy}<span class="spinner" aria-hidden="true"
          ></span>{t.working}{:else if needsSetup}{t.setUp}{:else}{t.renew}{/if}
      </button>
    </div>
  {/if}

  {#if store.signingError}
    <p class="alert alert-error" role="alert">
      <Icon name="alert" /><span>{store.signingError}</span>
    </p>
  {/if}
</div>

<style>
  .signing-setup {
    display: flex;
    flex-direction: column;
    gap: 8px;
    align-items: flex-start;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    flex-wrap: wrap;
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--warn);
  }
  .status[data-kind="ok"] .dot {
    background: var(--ok);
  }
  .status[data-kind="bad"] .dot {
    background: var(--danger);
  }
  .explain {
    margin: 0;
  }
  .buttons {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .alert {
    align-self: stretch;
    text-align: left;
  }
</style>
