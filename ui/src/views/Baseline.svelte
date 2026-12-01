<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { toast } from "svelte-sonner";

  import { Input } from "$lib/components/ui/input/index.js";

  let { root }: { root: string } = $props();

  /** How many matches are listed; a recursive baseline can be large. */
  const LIMIT = 200;

  /** `null` until the list is first opened. */
  let entries: string[] | null = $state(null);
  let query = $state("");

  const matches = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    return (entries ?? []).filter((entry) => entry.toLowerCase().includes(needle));
  });

  async function load() {
    try {
      entries = await invoke<string[]>("baseline", { root });
    } catch (failure) {
      toast.error(String(failure));
    }
  }

  onMount(() => {
    const stop = listen("state-changed", () => {
      if (entries !== null) load();
    });
    return () => {
      stop.then((unlisten) => unlisten());
    };
  });
</script>

<details
  ontoggle={(event) => {
    if (event.currentTarget.open && entries === null) load();
  }}
>
  <summary class="text-muted-foreground cursor-pointer text-sm select-none">
    Accepted entries (baseline)
  </summary>
  <div class="mt-3 space-y-2">
    {#if entries === null}
      <p class="text-muted-foreground text-sm">Loading…</p>
    {:else if entries.length === 0}
      <p class="text-muted-foreground text-sm">The baseline is empty.</p>
    {:else}
      <Input bind:value={query} placeholder={`Search ${entries.length} entries`} />
      <ul class="max-h-64 divide-y overflow-auto rounded-md border font-mono text-sm">
        {#each matches.slice(0, LIMIT) as entry (entry)}
          <li class="px-3 py-1 break-all">{entry}</li>
        {:else}
          <li class="text-muted-foreground px-3 py-1 font-sans">No entry matches.</li>
        {/each}
      </ul>
      {#if matches.length > LIMIT}
        <p class="text-muted-foreground text-xs">
          And {matches.length - LIMIT} more; narrow the search to see them.
        </p>
      {/if}
    {/if}
  </div>
</details>
