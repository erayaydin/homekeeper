<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { toast } from "svelte-sonner";

  import ScrollTextIcon from "@lucide/svelte/icons/scroll-text";

  import { TITLE } from "$lib/app.js";
  import EmptyState from "$lib/components/empty-state.svelte";
  import { Badge } from "$lib/components/ui/badge/index.js";

  type Kind = "new" | "action" | "info" | "warning";
  type Entry = { at: number; kind: Kind; text: string };

  let attached = $state(false);
  let entries: Entry[] = $state([]);
  let loaded = $state(false);

  const labels: Record<Kind, string> = {
    new: "New",
    action: "You",
    info: "Engine",
    warning: "Warning",
  };

  const time = (at: number) =>
    new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });

  async function load() {
    try {
      ({ attached, entries } = await invoke<{ attached: boolean; entries: Entry[] }>("activity"));
    } catch (failure) {
      toast.error(String(failure));
    }
    loaded = true;
  }

  onMount(() => {
    load();
    const stop = listen("state-changed", load);
    return () => {
      stop.then((unlisten) => unlisten());
    };
  });
</script>

<section class="space-y-6">
  <header>
    <h2 class="text-lg font-semibold">Activity</h2>
    <p class="text-muted-foreground text-sm">What happened since {TITLE} started, newest first.</p>
  </header>

  {#if attached}
    <p class="rounded-lg border p-3 text-sm">
      {TITLE}'s background service does the watching, outside this window, so its events are not
      listed here. Only what you do here is.
    </p>
  {/if}

  {#if loaded && entries.length === 0}
    <EmptyState icon={ScrollTextIcon} title="Nothing yet" text="Events show up here as they happen." />
  {:else}
    <ul class="divide-y rounded-lg border">
      {#each entries as entry, index (index)}
        <li class="flex items-center gap-3 px-3 py-2 text-sm">
          <time class="text-muted-foreground shrink-0 whitespace-nowrap tabular-nums">{time(entry.at)}</time>
          <Badge
            variant={entry.kind === "warning" ? "destructive" : entry.kind === "new" ? "default" : "secondary"}
            class="w-16 justify-center">{labels[entry.kind]}</Badge
          >
          <span class={entry.kind === "new" ? "font-mono break-all" : "break-words"}>{entry.text}</span>
        </li>
      {/each}
    </ul>
  {/if}
</section>
