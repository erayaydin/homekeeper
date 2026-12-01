<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";

  type Folder = {
    root: string;
    rootShown: string;
    recursive: boolean;
    rules: number;
    baseline: number | null;
  };

  let folders: Folder[] = $state([]);
  let loaded = $state(false);
  let busy = $state(false);
  let error = $state("");
  /** The action that asks for a second click, as `action:root`. */
  let confirming = $state("");

  async function load() {
    try {
      folders = await invoke<Folder[]>("folders");
      error = "";
    } catch (failure) {
      error = String(failure);
    }
    loaded = true;
  }

  async function act(command: string, args: Record<string, unknown> = {}) {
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

  /** Runs `command` on the second click within three seconds. */
  function confirmThen(command: string, folder: Folder) {
    const id = `${command}:${folder.root}`;
    if (confirming !== id) {
      confirming = id;
      setTimeout(() => {
        if (confirming === id) confirming = "";
      }, 3000);
      return;
    }
    confirming = "";
    act(command, { root: folder.root });
  }

  const asking = (command: string, folder: Folder) =>
    confirming === `${command}:${folder.root}`;

  const plural = (count: number, word: string) =>
    `${count} ${word}${count === 1 ? "" : "s"}`;

  onMount(() => {
    load();
    const stop = listen("state-changed", load);
    return () => {
      stop.then((unlisten) => unlisten());
    };
  });
</script>

<div>
  <header>
    <h2>Folders</h2>
    <button onclick={() => act("add_folder", { recursive: false })} disabled={busy}>
      Add folder…
    </button>
  </header>
  <p class="hint">
    Watched folders. Only direct children are checked, unless a folder is recursive.
  </p>

  {#if error}
    <p class="error">{error}</p>
  {:else if loaded && folders.length === 0}
    <p class="empty">No folders watched yet.</p>
  {/if}

  {#if folders.length > 0}
    <ul class="list">
      {#each folders as folder (folder.root)}
        <li>
          <div class="about">
            <span class="name">{folder.rootShown}</span>
            <small>
              {plural(folder.rules, "rule")} ·
              {folder.baseline === null ? "no baseline" : `baseline of ${folder.baseline}`}
            </small>
          </div>
          <span class="actions">
            <label>
              <input
                type="checkbox"
                checked={folder.recursive}
                disabled={busy}
                onchange={(event) =>
                  act("set_folder_recursive", {
                    root: folder.root,
                    recursive: event.currentTarget.checked,
                  })}
              />
              Recursive
            </label>
            <button
              class="quiet"
              onclick={() => confirmThen("retake_baseline", folder)}
              disabled={busy}
              title="Accept everything in the folder now"
            >
              {asking("retake_baseline", folder) ? "Sure?" : "Take baseline again"}
            </button>
            <button
              class="quiet danger"
              onclick={() => confirmThen("remove_folder", folder)}
              disabled={busy}
            >
              {asking("remove_folder", folder) ? "Sure?" : "Remove"}
            </button>
          </span>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .about {
    display: flex;
    flex-direction: column;
    gap: 0.125rem;
  }

  .about small {
    color: var(--muted);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 0.5rem;
  }

  label {
    display: flex;
    align-items: center;
    gap: 0.25rem;
    color: var(--muted);
  }
</style>
