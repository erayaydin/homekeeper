<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { toast } from "svelte-sonner";

  import { TITLE } from "$lib/app.js";
  import FolderPlusIcon from "@lucide/svelte/icons/folder-plus";

  import ConfirmButton from "$lib/components/confirm-button.svelte";
  import EmptyState from "$lib/components/empty-state.svelte";
  import { Badge } from "$lib/components/ui/badge/index.js";
  import { Button } from "$lib/components/ui/button/index.js";
  import { Label } from "$lib/components/ui/label/index.js";
  import { Switch } from "$lib/components/ui/switch/index.js";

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

  async function load() {
    try {
      folders = await invoke<Folder[]>("folders");
    } catch (failure) {
      toast.error(String(failure));
    }
    loaded = true;
  }

  async function act(command: string, args: Record<string, unknown>, done?: string) {
    busy = true;
    try {
      await invoke(command, args);
      if (done) toast.success(done);
      await load();
    } catch (failure) {
      toast.error(String(failure));
    } finally {
      busy = false;
    }
  }

  const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? "" : "s"}`;

  onMount(() => {
    load();
    const stop = listen("state-changed", load);
    return () => {
      stop.then((unlisten) => unlisten());
    };
  });
</script>

<section class="space-y-6">
  <header class="flex items-start justify-between gap-4">
    <div>
      <h2 class="text-lg font-semibold">Folders</h2>
      <p class="text-muted-foreground text-sm">
        Watched folders. Only direct children are checked, unless a folder is recursive.
      </p>
    </div>
    <Button onclick={() => act("add_folder", { recursive: false })} disabled={busy}>
      Add folder…
    </Button>
  </header>

  {#if loaded && folders.length === 0}
    <EmptyState
      icon={FolderPlusIcon}
      title="No folders watched yet"
      text="Pick a folder, and anything new that appears in it gets reported."
    >
      <Button onclick={() => act("add_folder", { recursive: false })} disabled={busy}>
        Add folder…
      </Button>
    </EmptyState>
  {/if}

  {#if folders.length > 0}
    <ul class="divide-y rounded-lg border">
      {#each folders as folder, index (folder.root)}
        <li class="flex flex-wrap items-center justify-between gap-3 px-3 py-3">
          <div class="space-y-1">
            <p class="font-mono text-sm break-all">{folder.rootShown}</p>
            <div class="flex gap-1">
              <Badge variant="secondary">{plural(folder.rules, "rule")}</Badge>
              {#if folder.baseline === null}
                <Badge variant="destructive">no baseline</Badge>
              {:else}
                <Badge variant="secondary">baseline of {folder.baseline}</Badge>
              {/if}
            </div>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <div class="flex items-center gap-2">
              <Switch
                id={`recursive-${index}`}
                checked={folder.recursive}
                disabled={busy}
                onCheckedChange={(recursive) =>
                  act("set_folder_recursive", { root: folder.root, recursive })}
              />
              <Label for={`recursive-${index}`}>Recursive</Label>
            </div>
            <ConfirmButton
              label="Take baseline again"
              title={`Take the baseline of ${folder.rootShown} again?`}
              description="Everything in the folder now is accepted, and stops being reported."
              action="Take baseline"
              disabled={busy}
              onconfirm={() =>
                act("retake_baseline", { root: folder.root }, `Took the baseline of ${folder.rootShown}`)}
            />
            <ConfirmButton
              label="Remove"
              variant="ghost"
              title={`Stop watching ${folder.rootShown}?`}
              description={`The folder stays as it is; ${TITLE} stops watching it and deletes its baseline.`}
              action="Stop watching"
              destructive
              disabled={busy}
              onconfirm={() =>
                act("remove_folder", { root: folder.root }, `Stopped watching ${folder.rootShown}`)}
            />
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</section>
