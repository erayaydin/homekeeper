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
  let confirming = $state("");
  let allowing = $state("");
  let rule = $state("");

  const key = (entry: Entry) => `${entry.root}\u0000${entry.path}`;
  const ref = ({ root, path }: Entry) => ({ root, path });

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

  async function act(command: string, args: Record<string, unknown>) {
    busy = true;
    try {
      await invoke(command, args);
      await load();
    } catch (failure) {
      error = String(failure);
    } finally {
      busy = false;
    }
  }

  const accept = (chosen: Entry[]) => act("accept", { entries: chosen.map(ref) });

  function trash(entry: Entry) {
    if (confirming !== key(entry)) {
      confirming = key(entry);
      setTimeout(() => {
        if (confirming === key(entry)) confirming = "";
      }, 3000);
      return;
    }
    confirming = "";
    act("trash", { entries: [ref(entry)] });
  }

  function startAllow(entry: Entry) {
    allowing = key(entry);
    rule = `/${entry.path}`;
  }

  async function allow(entry: Entry) {
    const text = rule.trim();
    if (!text) return;
    allowing = "";
    await act("allow", { root: entry.root, rule: text });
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
        {#each group.entries as entry (key(entry))}
          <li>
            <span class="name">{entry.path}{entry.isDir ? "/" : ""}</span>
            {#if allowing === key(entry)}
              <form
                class="rule"
                onsubmit={(event) => {
                  event.preventDefault();
                  allow(entry);
                }}
              >
                <!-- svelte-ignore a11y_autofocus -->
                <input bind:value={rule} aria-label="Allow rule" autofocus />
                <button type="submit" disabled={busy}>Allow</button>
                <button type="button" class="quiet" onclick={() => (allowing = "")}>Cancel</button>
                <small>A .gitignore-style rule for {group.rootShown}, on every machine.</small>
              </form>
            {:else}
              <span class="actions">
                <button class="quiet" onclick={() => startAllow(entry)} disabled={busy}>Allow...</button>
                <button class="quiet" onclick={() => act("reveal", { entry: ref(entry) })}>Reveal</button>
                <button
                  class="quiet danger"
                  onclick={() => trash(entry)}
                  disabled={busy}
                >
                  {confirming === key(entry) ? "Sure?" : "Trash"}
                </button>
                <button onclick={() => accept([entry])} disabled={busy}>Accept</button>
              </span>
            {/if}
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

  .actions,
  .rule {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 0.5rem;
  }

  .rule small {
    flex-basis: 100%;
    text-align: right;
    color: var(--muted);
  }

  input {
    font: inherit;
    font-family: ui-monospace, monospace;
    padding: 0.25rem 0.5rem;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: transparent;
    color: inherit;
  }

  button.quiet {
    border-color: var(--line);
    color: var(--muted);
  }

  button.danger {
    color: var(--error);
  }

  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
