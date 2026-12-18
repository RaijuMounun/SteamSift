<script lang="ts">
  // M1 debug view (spec 002): proves that every field arrives on its own. Not the real UI (M2).
  import { Channel, invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import * as fmt from "$lib/format";
  import { Library } from "$lib/library.svelte";
  import type { LoadEvent, SetupStatus } from "$lib/types";

  const library = new Library();
  let setup = $state<SetupStatus | null>(null);
  let apiKey = $state("");
  // Shown when there is no key, when Steam refused the saved one, or when the user asks.
  let changingKey = $state(false);
  let message = $state("");
  let loading = $state(false);

  async function refreshSetup() {
    setup = await invoke<SetupStatus>("setup_status");
  }

  // A load asked for while one runs (after a login or a new key) runs when it ends.
  let reloadRequested = false;

  async function load() {
    if (loading) {
      reloadRequested = true;
      return;
    }
    loading = true;
    library.finished = false;
    const channel = new Channel<LoadEvent>();
    channel.onmessage = (event) => library.apply(event);
    try {
      await invoke("start_load", { onEvent: channel });
    } catch (e) {
      message = String(e);
    } finally {
      loading = false;
    }
    // A load may have renewed the Steam session; show its current state.
    await refreshSetup();
    if (reloadRequested) {
      reloadRequested = false;
      void load();
    }
  }

  async function saveKey() {
    try {
      await invoke("save_api_key", { key: apiKey });
      apiKey = "";
      changingKey = false;
      message = "API anahtarı kaydedildi.";
      await refreshSetup();
      void load();
    } catch (e) {
      message = String(e);
    }
  }

  async function forgetKey() {
    try {
      await invoke("delete_api_key");
      message = "API anahtarı silindi.";
      await refreshSetup();
    } catch (e) {
      message = String(e);
    }
  }

  async function login() {
    try {
      await invoke("open_steam_login");
    } catch (e) {
      message = String(e);
    }
  }

  async function logout() {
    try {
      await invoke("steam_logout");
      message = "Steam oturumu kapatıldı.";
      await refreshSetup();
    } catch (e) {
      message = String(e);
    }
  }

  // The session renews itself on each load; still expired after a load means log in again.
  const loginExpired = $derived(
    setup?.steam_login_expires_at != null && setup.steam_login_expires_at * 1000 < Date.now(),
  );

  const keyRefused = $derived(
    library.sources.achievements?.state === "failed" && library.sources.achievements.error.includes("Web API key"),
  );

  onMount(() => {
    void refreshSetup().then(load);
    // The login window reports a finished login; then the family list can load.
    const unlisten = listen("steam-login", () => {
      message = "Steam'e giriş yapıldı.";
      void refreshSetup().then(load);
    });
    return () => void unlisten.then((stop) => stop());
  });
</script>

<main>
  <header>
    <h1>SteamSift <small>M1 debug</small></h1>
    <span class="count">{library.rows.length} oyun</span>
    <button onclick={load} disabled={loading}>{loading ? "Yükleniyor…" : "Yenile"}</button>
  </header>

  {#if setup}
    {#each setup.problems as problem (problem)}
      <p class="problem">{problem}</p>
    {/each}
    <section class="setup">
      <p>
        Hesap: <strong>{setup.account?.persona_name ?? "—"}</strong>
        · API anahtarı:
        {#if setup.has_api_key}var <button onclick={() => (changingKey = !changingKey)}>Değiştir</button>
          <button onclick={forgetKey}>Sil</button>{:else}yok{/if}
        · Steam girişi:
        {#if setup.steam_login && !loginExpired}var <button onclick={logout}>Çıkış yap</button>{:else}{setup.steam_login
            ? "süresi doldu"
            : "yok"}
          <button onclick={login}>Steam'e giriş yap</button>{/if}
      </p>
      {#if !setup.has_api_key || changingKey || keyRefused}
        <label>
          Web API anahtarı (<code>{setup.api_key_page}</code>)
          <input bind:value={apiKey} placeholder="32 karakter" />
          <button onclick={saveKey}>Kaydet</button>
        </label>
      {/if}
      {#if message}<p class="message">{message}</p>{/if}
    </section>
  {/if}

  <section class="sources">
    {#each Object.entries(library.sources) as [source, state] (source)}
      <span class="source {state.state}">
        {source}:
        {#if state.state === "done"}{state.updated} güncellendi
        {:else if state.state === "skipped"}{state.reason}
        {:else if state.state === "failed"}{state.error}
        {:else}çalışıyor…{/if}
      </span>
    {/each}
  </section>

  <table>
    <thead>
      <tr>
        <th>appid</th><th>Ad</th><th>Sahip</th><th>Alındı</th><th>Süre</th><th>İnceleme</th><th>Sayı</th>
        <th>%</th><th>MC</th><th>Yayıncı</th><th>Fiyat</th><th>Başarım</th><th>Tag</th>
      </tr>
    </thead>
    <tbody>
      {#each library.rows as id (id)}
        {@const g = library.games[id] ?? {}}
        <tr>
          <td class="num">{id}</td>
          <td>{g.name ?? "·"}</td>
          <td class="num">{Array.isArray(g.owners) ? g.owners.length : "·"}</td>
          <td>{fmt.date(g.acquired_at) || "·"}</td>
          <td class="num">{fmt.hours(g.playtime_minutes) || "·"}</td>
          <td>{g.review_label ?? "·"}</td>
          <td class="num">{fmt.count(g.review_count) || "·"}</td>
          <td class="num">{g.review_percentage ?? "·"}</td>
          <td class="num">{g.metacritic_score ?? "·"}</td>
          <td>{fmt.list(g.publishers) || "·"}</td>
          <td class="num">{fmt.price(g.price_cents) || "·"}</td>
          <td class="num">{fmt.achievements(g.achievements) || "·"}</td>
          <td>{fmt.tags(g.tag_ids, library.tagNames) || "·"}</td>
        </tr>
      {/each}
    </tbody>
  </table>
</main>

<style>
  main {
    font-family: system-ui, sans-serif;
    font-size: 13px;
    padding: 12px;
  }
  header {
    display: flex;
    gap: 12px;
    align-items: baseline;
  }
  h1 {
    font-size: 18px;
    margin: 0;
  }
  small,
  .count {
    opacity: 0.6;
  }
  .setup label {
    display: block;
    margin: 6px 0;
  }
  .setup input {
    width: 100%;
    box-sizing: border-box;
  }
  .problem,
  .warn,
  .failed {
    color: #c0392b;
  }
  .sources {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin: 8px 0;
  }
  .source {
    padding: 2px 6px;
    border-radius: 4px;
    background: #8881;
  }
  .done {
    color: #1e8449;
  }
  .skipped {
    color: #9a7d0a;
  }
  table {
    border-collapse: collapse;
    width: 100%;
  }
  th,
  td {
    border-bottom: 1px solid #8883;
    padding: 2px 6px;
    text-align: left;
    white-space: nowrap;
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
</style>
