<script lang="ts">
  import * as api from "../lib/api";
  import { useStore } from "../lib/store.svelte";
  import { PRODUCT, REPO_URL, strings } from "../lib/strings";

  const store = useStore();
  const t = strings.about;
</script>

<div class="page">
  <header class="hero">
    <img src="/doppel.png" alt="" width="112" height="112" />
    <h2 class="product">{PRODUCT}</h2>
    <p class="slogan">{strings.slogan}</p>
    <p class="muted">{t.version(store.status?.app_version ?? "")}</p>
    {#if store.update?.available}
      <p class="update">
        <span class="dot" aria-hidden="true"></span>
        {t.updateAvailable(store.update.latest_version)}
        <button
          type="button"
          class="btn"
          onclick={() => (store.view = "settings")}
        >
          {t.openSettings}
        </button>
      </p>
    {/if}
    <p class="lead">{t.description}</p>
    <a
      href={REPO_URL}
      onclick={(event) => {
        event.preventDefault();
        void api.openUrl(REPO_URL);
      }}
    >
      {t.repo}
    </a>
  </header>

  <section class="panel section" aria-labelledby="disclaimer">
    <h2 id="disclaimer">{t.disclaimerTitle}</h2>
    <p>{t.disclaimer}</p>
  </section>

  <section class="panel section" aria-labelledby="credits">
    <h2 id="credits">{t.creditsTitle}</h2>
    <ul>
      {#each t.credits as credit (credit.text)}
        {@const link = credit.link}
        <li>
          {credit.text}
          {#if link}
            <a
              href={link.url}
              onclick={(event) => {
                event.preventDefault();
                void api.openUrl(link.url);
              }}
            >
              {link.label}
            </a>
          {/if}
        </li>
      {/each}
    </ul>
    <p class="muted small">{t.license}</p>
  </section>
</div>

<style>
  .slogan {
    margin: 2px 0 4px;
    font-weight: 600;
    color: var(--accent-text, var(--accent));
  }
  .page {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 4px 20px 28px;
    max-width: 640px;
    margin: 0 auto;
    width: 100%;
  }
  .hero {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 6px;
    padding: 8px 0 6px;
  }
  .hero img {
    border-radius: 22%;
    margin-bottom: 6px;
  }
  .product {
    font-size: 20px;
    letter-spacing: -0.01em;
  }
  .update {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .update .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent);
    flex: none;
  }
  .lead {
    max-width: 460px;
    margin-bottom: 4px;
  }
  .section {
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  ul {
    margin: 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
</style>
