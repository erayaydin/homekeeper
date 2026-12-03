<script lang="ts">
  import FolderIcon from "@lucide/svelte/icons/folder";
  import HouseIcon from "@lucide/svelte/icons/house";
  import InboxIcon from "@lucide/svelte/icons/inbox";
  import ListChecksIcon from "@lucide/svelte/icons/list-checks";
  import ScrollTextIcon from "@lucide/svelte/icons/scroll-text";
  import SettingsIcon from "@lucide/svelte/icons/settings";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { ModeWatcher } from "mode-watcher";
  import { onMount } from "svelte";

  import { TITLE } from "$lib/app.js";
  import { Badge } from "$lib/components/ui/badge/index.js";
  import { Toaster } from "$lib/components/ui/sonner/index.js";

  import Activity from "./views/Activity.svelte";
  import Folders from "./views/Folders.svelte";
  import Pending from "./views/Pending.svelte";
  import Rules from "./views/Rules.svelte";
  import Settings from "./views/Settings.svelte";
  import Setup from "./views/Setup.svelte";

  const VIEWS = [
    { id: "pending", name: "Pending", icon: InboxIcon, view: Pending },
    { id: "folders", name: "Folders", icon: FolderIcon, view: Folders },
    { id: "rules", name: "Rules", icon: ListChecksIcon, view: Rules },
    { id: "activity", name: "Activity", icon: ScrollTextIcon, view: Activity },
    { id: "settings", name: "Settings", icon: SettingsIcon, view: Settings },
  ];

  let current = $state("pending");
  let pending = $state(0);
  /** Whether the first-run setup shows; `null` until known. */
  let setup: boolean | null = $state(null);

  const View = $derived(VIEWS.find((view) => view.id === current)?.view ?? Pending);

  async function count() {
    try {
      pending = (await invoke<unknown[]>("pending")).length;
    } catch {
      // The Pending view shows the error.
    }
  }

  onMount(() => {
    invoke<{ needed: boolean }>("setup_state")
      .then((state) => (setup = state.needed))
      .catch(() => (setup = false));
    count();
    const stops = [
      listen("state-changed", count),
      // A click on a notification opens its view.
      listen<string>("open-view", (event) => {
        if (VIEWS.some((view) => view.id === event.payload)) {
          current = event.payload;
        }
      }),
    ];
    return () => {
      for (const stop of stops) {
        stop.then((unlisten) => unlisten());
      }
    };
  });
</script>

<ModeWatcher defaultMode="system" />
<Toaster />

{#if setup}
  <Setup ondone={() => (setup = false)} />
{:else if setup === false}
  <div class="flex h-screen">
    <nav class="bg-muted/40 flex w-52 shrink-0 flex-col gap-1 border-r p-3">
      <div class="mb-4 flex items-center gap-2 px-2 pt-1 font-semibold">
        <HouseIcon class="text-primary size-5" />
        {TITLE}
      </div>
      {#each VIEWS as item (item.id)}
        <button
          type="button"
          aria-current={current === item.id ? "page" : undefined}
          class={[
            "flex items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm transition-colors",
            current === item.id
              ? "bg-accent text-accent-foreground font-medium"
              : "text-muted-foreground hover:bg-accent/60 hover:text-foreground",
          ]}
          onclick={() => (current = item.id)}
        >
          <item.icon class="size-4" />
          <span class="flex-1">{item.name}</span>
          {#if item.id === "pending" && pending > 0}
            <Badge class="h-5 min-w-5 px-1.5 tabular-nums">{pending}</Badge>
          {/if}
        </button>
      {/each}
    </nav>

    <main class="flex-1 overflow-y-auto">
      <div class="mx-auto max-w-3xl p-6">
        <View />
      </div>
    </main>
  </div>
{/if}
