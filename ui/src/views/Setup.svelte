<script lang="ts">
  import HouseIcon from "@lucide/svelte/icons/house";
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { toast } from "svelte-sonner";

  import { TITLE } from "$lib/app.js";
  import { Button } from "$lib/components/ui/button/index.js";
  import { Checkbox } from "$lib/components/ui/checkbox/index.js";
  import { Label } from "$lib/components/ui/label/index.js";

  type Folder = { path: string; shown: string };

  let { ondone }: { ondone: () => void } = $props();

  let folders: Folder[] = $state([]);
  /** Ticked folders, by path as written in the config. */
  let ticked: Record<string, boolean> = $state({});
  let busy = $state(false);

  const chosen = $derived(folders.filter((folder) => ticked[folder.path]));

  async function add() {
    try {
      const folder = await invoke<Folder | null>("pick_folder");
      if (!folder) return;
      if (!folders.some((known) => known.path === folder.path)) folders.push(folder);
      ticked[folder.path] = true;
    } catch (failure) {
      toast.error(String(failure));
    }
  }

  async function start() {
    busy = true;
    try {
      await invoke("set_up", { paths: chosen.map((folder) => folder.path) });
      toast.success(`Watching ${chosen.length} ${chosen.length === 1 ? "folder" : "folders"}`);
      ondone();
    } catch (failure) {
      toast.error(String(failure));
    } finally {
      busy = false;
    }
  }

  onMount(async () => {
    try {
      const state = await invoke<{ suggestions: Folder[] }>("setup_state");
      folders = state.suggestions;
      ticked = Object.fromEntries(folders.map((folder) => [folder.path, true]));
    } catch (failure) {
      toast.error(String(failure));
    }
  });
</script>

<div class="flex min-h-screen items-center justify-center p-6">
  <div class="w-full max-w-lg space-y-6">
    <div class="space-y-3">
      <HouseIcon class="text-primary size-10" />
      <h1 class="text-2xl font-semibold">Welcome to {TITLE}</h1>
      <p class="text-muted-foreground">
        {TITLE} tells you when new files or folders appear where they should not, like apps leaving
        junk in your home folder.
      </p>
    </div>

    <div class="space-y-2">
      <h2 class="font-medium">Which folders should it watch?</h2>
      <p class="text-muted-foreground text-sm">
        What is in them now counts as accepted. Only what appears later is reported.
      </p>
      {#if folders.length > 0}
        <ul class="divide-y rounded-lg border">
          {#each folders as folder, index (folder.path)}
            <li class="flex items-center gap-3 px-3 py-2.5">
              <Checkbox id={`folder-${index}`} bind:checked={ticked[folder.path]} />
              <Label for={`folder-${index}`} class="font-mono break-all">{folder.shown}</Label>
            </li>
          {/each}
        </ul>
      {/if}
    </div>

    <div class="flex flex-wrap justify-between gap-2">
      <Button variant="outline" onclick={add} disabled={busy}>Add another folder…</Button>
      <Button onclick={start} disabled={busy || chosen.length === 0}>Start watching</Button>
    </div>
  </div>
</div>
