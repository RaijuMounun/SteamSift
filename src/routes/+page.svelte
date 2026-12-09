<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { formatVersion } from "$lib/version";

  let version = $state<string | null>(null);

  $effect(() => {
    invoke<string>("app_version")
      .then((v) => (version = formatVersion(v)))
      .catch(() => (version = null));
  });
</script>

<main>
  <h1>SteamSift</h1>
  <p class="version">{version ?? ""}</p>
</main>

<style>
  main {
    display: grid;
    place-content: center;
    min-height: 100vh;
    margin: 0;
    font-family: system-ui, sans-serif;
    text-align: center;
  }
  .version {
    opacity: 0.6;
    min-height: 1.5em;
  }
</style>
