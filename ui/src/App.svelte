<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";

  type Entry = {
    root: string;
    rootShown: string;
    path: string;
    isDir: boolean;
  };

  type Group = {
    root: string;
    rootShown: string;
    entries: Entry[];
  };

  let entries: Entry[] = $state([]);
  let loaded = $state(false);
  let busy = $state(false);
  let error = $state("");

  const groups: Group[] = $derived.by(() => {
    const byRoot = new Map<string, Group>();
    for (const entry of entries) {
      let group = byRoot.get(entry.root);
      if (!group) {
        group = { root: entry.root, rootShown: entry.rootShown, entries: [] };
        byRoot.set(entry.root, group);
      }
      group.entries.push(entry);
    }
    return [...byRoot.values()];
  });

  async function load() {
    try {
      entries = await invoke<Entry[]>("pending");
      error = "";
    } catch (failure) {
      error = String(failure);
    }
    loaded = true;
  }

  async function accept(chosen: Entry[]) {
    busy = true;
    try {
      await invoke("accept", {
        entries: chosen.map(({ root, path }) => ({ root, path })),
      });
      await load();
    } catch (failure) {
      error = String(failure);
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    load();
    const stop = listen("pending-changed", load);
    return () => {
      stop.then((unlisten) => unlisten());
    };
  });
</script>

<main>
  <header>
    <h1>Pending</h1>
    {#if entries.length > 1}
      <button onclick={() => accept(entries)} disabled={busy}>Accept all</button>
    {/if}
  </header>
  <p class="hint">
    New entries nobody has accepted or allowed yet. Accepting one keeps it, on this machine.
  </p>

  {#if error}
    <p class="error">{error}</p>
  {:else if loaded && entries.length === 0}
    <p class="empty">Nothing pending. No litterbugs in sight.</p>
  {/if}

  {#each groups as group (group.root)}
    <section>
      <h2>{group.rootShown}</h2>
      <ul>
        {#each group.entries as entry (entry.path)}
          <li>
            <span class="name">{entry.path}{entry.isDir ? "/" : ""}</span>
            <button onclick={() => accept([entry])} disabled={busy}>Accept</button>
          </li>
        {/each}
      </ul>
    </section>
  {/each}
</main>

<style>
  :global(:root) {
    color-scheme: light dark;
    --text: #1f2328;
    --muted: #59636e;
    --line: #d1d9e0;
    --accent: #2f6f5e;
    --error: #b42318;
    --background: #ffffff;
  }

  @media (prefers-color-scheme: dark) {
    :global(:root) {
      --text: #e6edf3;
      --muted: #9198a1;
      --line: #3d444d;
      --accent: #5fb49c;
      --error: #f97066;
      --background: #151b23;
    }
  }

  :global(body) {
    margin: 0;
    background: var(--background);
    color: var(--text);
    font-family: system-ui, sans-serif;
  }

  main {
    max-width: 48rem;
    margin: 0 auto;
    padding: 1.5rem 2rem;
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  h1 {
    margin: 0;
    font-size: 1.5rem;
  }

  h2 {
    margin: 1.5rem 0 0.5rem;
    font-size: 0.875rem;
    color: var(--muted);
    font-weight: 600;
  }

  .hint,
  .empty {
    color: var(--muted);
  }

  .error {
    color: var(--error);
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 8px;
  }

  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.5rem 0.75rem;
  }

  li + li {
    border-top: 1px solid var(--line);
  }

  .name {
    font-family: ui-monospace, monospace;
    overflow-wrap: anywhere;
  }

  button {
    border: 1px solid var(--accent);
    border-radius: 6px;
    background: transparent;
    color: var(--accent);
    padding: 0.25rem 0.75rem;
    font: inherit;
    cursor: pointer;
  }

  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
