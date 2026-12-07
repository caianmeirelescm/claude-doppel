<script lang="ts">
  import { onMount } from "svelte";

  import * as api from "../lib/api";
  import type { DoctorReport, SigningIdentity } from "../lib/api";
  import { errorText, useStore } from "../lib/store.svelte";
  import { strings } from "../lib/strings";
  import CliInstall from "./CliInstall.svelte";
  import Icon from "./Icon.svelte";
  import SigningSetup from "./SigningSetup.svelte";
  import Toggle from "./Toggle.svelte";
  import UpdateSection from "./UpdateSection.svelte";

  const store = useStore();
  const t = strings.settings;
  const uid = $props.id();

  let allIdentities = $state<SigningIdentity[]>([]);
  let report = $state<DoctorReport | null>(null);
  let running = $state(false);
  let claudeError = $state<string | null>(null);
  let signingError = $state<string | null>(null);
  let maxError = $state<string | null>(null);
  let defaultError = $state<string | null>(null);
  let doctorError = $state<string | null>(null);
  let maxDraft = $state<number | string>(store.settings?.max_instances ?? 10);
  let savedFlash = $state<string | null>(null);

  // Doppel Local Signing has its own choice; the picker lists the other certificates of the keychain.
  const identities = $derived(
    allIdentities.filter((i) => i.name !== "Doppel Local Signing"),
  );

  function loadIdentities() {
    void api
      .signingIdentities()
      .then((list) => (allIdentities = list))
      .catch(() => {});
  }

  onMount(loadIdentities);
  // The list changes when the local certificate becomes trusted.
  $effect(() => {
    void store.status?.signing.local.state;
    loadIdentities();
  });

  $effect(() => {
    if (store.settings) maxDraft = store.settings.max_instances;
  });

  const choice = $derived(
    store.settings?.signing ?? store.status?.signing.choice ?? "doppel-local",
  );
  const mode = $derived(
    choice === "doppel-local"
      ? "local"
      : choice === "adhoc"
        ? "adhoc"
        : "identity",
  );
  const identityValue = $derived(mode === "identity" ? choice : "");
  const signing = $derived(store.status?.signing);
  const base = $derived(store.status?.base);

  function flash(text: string) {
    savedFlash = text;
    setTimeout(() => {
      if (savedFlash === text) savedFlash = null;
    }, 2000);
  }

  async function changeClaude() {
    claudeError = null;
    const path = await api.pickClaudeAppPath().catch(() => null);
    if (!path) return;
    claudeError = await store.setSetting("base-app-path", path);
    if (!claudeError) flash(t.claude);
  }

  async function autoClaude() {
    claudeError = await store.setSetting("base-app-path", "auto");
    if (!claudeError) flash(t.claude);
  }

  async function setSigning(value: string) {
    signingError = await store.setSetting("signing", value);
    if (!signingError) flash(t.signing);
  }

  async function saveMax() {
    const n = Math.round(Number(maxDraft));
    if (!Number.isFinite(n) || n < 1 || n > 10) {
      maxError = t.maxInstancesHint;
      return;
    }
    maxError = await store.setSetting("max-instances", n);
    if (!maxError) flash(t.maxInstances);
  }

  async function setDefaultCheck(on: boolean) {
    defaultError = await store.setSetting("default-update-check", on);
    if (defaultError && store.settings)
      store.settings.default_update_check = !on;
  }

  async function runDoctor() {
    running = true;
    doctorError = null;
    try {
      report = await api.doctor();
    } catch (e) {
      doctorError = errorText(api.toApiError(e));
    } finally {
      running = false;
    }
  }

  const statusText = (s: "pass" | "warn" | "fail") =>
    s === "pass" ? t.statusPass : s === "warn" ? t.statusWarn : t.statusFail;
</script>

<div class="page">
  <p class="saved small muted" role="status">
    {savedFlash ? `${savedFlash}: ${strings.common.saved}` : ""}
  </p>

  <UpdateSection />

  <section class="panel section" aria-labelledby="{uid}-claude">
    <h2 id="{uid}-claude">{t.claude}</h2>
    <dl class="rows">
      <div class="row">
        <dt>{t.claudePath}</dt>
        <dd>
          {#if base}
            <span class="mono">{base.path}</span>
            <span class="muted small">
              {t.claudeVersion(base.version)} · {store.settings?.base_app_path
                ? t.claudeCustom
                : t.claudeAuto}
            </span>
          {:else}
            <span class="muted">{t.claudeNone}</span>
            {#if store.status?.base_error}<span class="error-text">
                {store.status.base_error}
              </span>{/if}
          {/if}
        </dd>
      </div>
    </dl>
    {#if !store.shortcut}
      <div class="buttons">
        <button type="button" class="btn" onclick={changeClaude}>
          {t.changeLocation}
        </button>
        {#if store.settings?.base_app_path}
          <button type="button" class="btn btn-quiet" onclick={autoClaude}>
            {t.useAuto}
          </button>
        {/if}
      </div>
    {/if}
    {#if claudeError}<p class="error-text" role="alert">{claudeError}</p>{/if}
  </section>

  {#if !store.shortcut}
    <section class="panel section" aria-labelledby="{uid}-signing">
      <h2 id="{uid}-signing">{t.signing}</h2>
      <p class="muted">{t.signingLead}</p>

      <div class="status-line" data-ready={signing?.ready ?? false}>
        <span class="dot" aria-hidden="true"></span>
        <span>
          {signing?.ready ? t.signingStatusReady : t.signingStatusNotReady}
        </span>
        {#if signing?.message}<span class="muted small">
            · {signing.message}
          </span>{/if}
      </div>

      <div role="radiogroup" aria-label={t.signing} class="choices">
        <label class="choice">
          <input
            type="radio"
            name="{uid}-signing"
            checked={mode === "local"}
            onchange={() => setSigning("doppel-local")}
          />
          <span>
            <span class="label">{t.signingLocal}</span>
            <span class="hint">{t.signingLocalHint}</span>
          </span>
        </label>

        <label class="choice">
          <input
            type="radio"
            name="{uid}-signing"
            checked={mode === "identity"}
            disabled={identities.length === 0}
            onchange={() =>
              identities[0] && setSigning(`identity:${identities[0].sha1}`)}
          />
          <span class="grow">
            <span class="label">{t.signingOther}</span>
            <span class="hint">
              {identities.length === 0
                ? t.signingNoIdentities
                : t.signingOtherHint}
            </span>
            {#if identities.length > 0}
              <select
                class="select"
                aria-label={t.signingOther}
                value={identityValue}
                onchange={(e) =>
                  e.currentTarget.value && setSigning(e.currentTarget.value)}
              >
                <option value="" disabled>{t.signingPick}</option>
                {#each identities as identity (identity.sha1)}
                  <option value="identity:{identity.sha1}">
                    {identity.name}
                  </option>
                {/each}
              </select>
            {/if}
          </span>
        </label>

        <label class="choice">
          <input
            type="radio"
            name="{uid}-signing"
            checked={mode === "adhoc"}
            onchange={() => setSigning("adhoc")}
          />
          <span>
            <span class="label">{t.signingAdhoc}</span>
            <span class="hint">{t.signingAdhocHint}</span>
          </span>
        </label>
      </div>

      {#if mode === "adhoc"}
        <p class="alert alert-warn" role="alert">
          <Icon name="alert" /><span>{t.signingAdhocWarning}</span>
        </p>
      {/if}

      <!-- Status of the Doppel Local Signing certificate and the explicit "Set up signing" button. -->
      <div id="signing-setup">
        <SigningSetup />
      </div>
      {#if signingError}<p class="error-text" role="alert">
          {signingError}
        </p>{/if}
    </section>
  {/if}

  <section class="panel section" aria-labelledby="{uid}-limits">
    <h2 id="{uid}-limits">{t.limits}</h2>
    <div class="field max">
      <label for="{uid}-max">{t.maxInstances}</label>
      <input
        id="{uid}-max"
        class="input"
        type="number"
        min="1"
        max="10"
        step="1"
        bind:value={maxDraft}
        aria-describedby="{uid}-max-hint"
        aria-invalid={maxError ? "true" : undefined}
        onchange={saveMax}
      />
      <span id="{uid}-max-hint" class="hint" class:error-text={maxError}>
        {maxError ?? t.maxInstancesHint}
      </span>
    </div>
    {#if !store.shortcut}
      <Toggle
        checked={store.settings?.default_update_check ?? true}
        label={t.defaultUpdateCheck}
        hint={t.defaultUpdateCheckHint}
        onchange={setDefaultCheck}
      />
    {/if}
    {#if defaultError}<p class="error-text" role="alert">{defaultError}</p>{/if}
  </section>

  {#if !store.shortcut}
    <section class="panel section" aria-labelledby="{uid}-maint">
      <h2 id="{uid}-maint">{t.maintenance}</h2>
      <div class="buttons">
        <button
          type="button"
          class="btn"
          disabled={store.outdated.length === 0 || !store.canBuild}
          onclick={() => store.rebuildAll()}
        >
          <Icon name="refresh" size={14} />{t.updateAll}
        </button>
        <button
          type="button"
          class="btn"
          disabled={!store.canBuild}
          onclick={() => store.startImport()}
        >
          {t.import}
        </button>
      </div>
      {#if store.outdated.length === 0}
        <p class="hint">{t.updateAllNone}</p>
      {/if}
    </section>
  {/if}

  <section class="panel section" aria-labelledby="{uid}-cli">
    <h2 id="{uid}-cli">{strings.cli.title}</h2>
    <CliInstall />
  </section>

  <section class="panel section" aria-labelledby="{uid}-doctor">
    <h2 id="{uid}-doctor">{t.diagnostics}</h2>
    <p class="muted">{t.diagnosticsHint}</p>
    <div class="buttons">
      <button type="button" class="btn" onclick={runDoctor} disabled={running}>
        {#if running}<span class="spinner" aria-hidden="true"
          ></span>{t.running}{:else}{t.runDiagnostics}{/if}
      </button>
    </div>
    {#if doctorError}<p class="error-text" role="alert">{doctorError}</p>{/if}
    {#if report}
      {#if report.checks.length === 0}
        <p class="hint">{t.diagnosticsEmpty}</p>
      {:else}
        <ul class="checks" aria-label={t.diagnostics}>
          {#each report.checks as check, i (i)}
            <li class="check {check.status}" data-status={check.status}>
              <span class="badge">
                <Icon
                  name={check.status === "pass"
                    ? "check"
                    : check.status === "warn"
                      ? "alert"
                      : "x"}
                  size={13}
                />
                {statusText(check.status)}
              </span>
              <div>
                <p>
                  <strong>{check.name}</strong>
                  <span class="muted small">
                    · {check.scope === "global" ? t.global : check.scope}
                  </span>
                </p>
                <p class="small muted">{check.detail}</p>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </section>
</div>

<style>
  .page {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 4px 20px 28px;
    max-width: 760px;
    margin: 0 auto;
    width: 100%;
  }
  .saved {
    min-height: 18px;
    margin: -14px 0;
  }
  .section {
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .rows {
    margin: 0;
  }
  .row {
    display: grid;
    grid-template-columns: 110px 1fr;
    gap: 12px;
  }
  dt {
    color: var(--text-2);
  }
  dd {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .buttons {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .status-line {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .status-line .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--warn);
  }
  .status-line[data-ready="true"] .dot {
    background: var(--ok);
  }
  .choices {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .choice {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    cursor: pointer;
  }
  .choice:has(input:checked) {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .choice input {
    margin-top: 3px;
    accent-color: var(--accent);
  }
  .choice > span {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .choice .grow {
    flex: 1;
    gap: 6px;
  }
  .max .input {
    width: 120px;
  }
  .checks {
    list-style: none;
    margin: 4px 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .check {
    display: flex;
    gap: 12px;
    align-items: flex-start;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    border: 1px solid var(--border);
  }
  .badge {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 76px;
    font-size: 11.5px;
    font-weight: 650;
  }
  .check.pass .badge {
    color: var(--ok-text);
  }
  .check.warn .badge {
    color: var(--warn-text);
  }
  .check.fail .badge {
    color: var(--danger-text);
  }
</style>
