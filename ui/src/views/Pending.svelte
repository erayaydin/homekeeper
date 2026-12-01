<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { toast } from "svelte-sonner";

  import CircleCheckIcon from "@lucide/svelte/icons/circle-check";

  import ConfirmButton from "$lib/components/confirm-button.svelte";
  import EmptyState from "$lib/components/empty-state.svelte";
  import { Button } from "$lib/components/ui/button/index.js";
  import { Input } from "$lib/components/ui/input/index.js";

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
  /** The entry whose allow rule is being written, and the rule. */
  let allowing = $state("");
  let rule = $state("");

  const key = (entry: Entry) => `${entry.root}\u0000${entry.path}`;
  const ref = ({ root, path }: Entry) => ({ root, path });
  const shown = (entry: Entry) => `${entry.path}${entry.isDir ? "/" : ""}`;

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

  const accept = (chosen: Entry[]) =>
    act(
      "accept",
      { entries: chosen.map(ref) },
      chosen.length === 1 ? `Accepted ${shown(chosen[0])}` : `Accepted ${chosen.length} entries`,
    );

  function startAllow(entry: Entry) {
    allowing = key(entry);
    rule = `/${entry.path}`;
  }

  async function allow(entry: Entry) {
    const text = rule.trim();
    if (!text) return;
    allowing = "";
    await act("allow", { root: entry.root, rule: text }, `Allowed ${text}`);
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
  <header class="flex items-start justify-between gap-4">
    <div>
      <h2 class="text-lg font-semibold">Pending</h2>
      <p class="text-muted-foreground text-sm">
        New entries nobody has accepted or allowed yet. Accepting one keeps it, on this machine.
      </p>
    </div>
    {#if entries.length > 1}
      <Button onclick={() => accept(entries)} disabled={busy}>Accept all</Button>
    {/if}
  </header>

  {#if loaded && entries.length === 0}
    <EmptyState
      icon={CircleCheckIcon}
      title="Nothing pending"
      text="No litterbugs in sight. New files and folders show up here as they appear."
    />
  {/if}

  {#each groups as group (group.root)}
    <div class="space-y-2">
      <h3 class="text-muted-foreground text-sm font-medium">{group.rootShown}</h3>
      <ul class="divide-y rounded-lg border">
        {#each group.entries as entry (key(entry))}
          <li class="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
            <span class="font-mono text-sm break-all">{shown(entry)}</span>
            {#if allowing === key(entry)}
              <form
                class="flex w-full flex-wrap items-center gap-2"
                onsubmit={(event) => {
                  event.preventDefault();
                  allow(entry);
                }}
              >
                <Input
                  bind:value={rule}
                  class="min-w-48 flex-1 font-mono"
                  aria-label="Allow rule"
                  autofocus
                />
                <Button type="submit" size="sm" disabled={busy}>Allow</Button>
                <Button type="button" size="sm" variant="ghost" onclick={() => (allowing = "")}>
                  Cancel
                </Button>
                <p class="text-muted-foreground w-full text-xs">
                  A .gitignore-style rule for {group.rootShown}, on every machine.
                </p>
              </form>
            {:else}
              <div class="flex flex-wrap gap-1">
                <Button size="sm" variant="ghost" onclick={() => startAllow(entry)} disabled={busy}>
                  Allow…
                </Button>
                <Button size="sm" variant="ghost" onclick={() => act("reveal", { entry: ref(entry) })}>
                  Reveal
                </Button>
                <ConfirmButton
                  label="Trash"
                  variant="ghost"
                  title={`Move ${shown(entry)} to the trash?`}
                  description="It goes to the system trash, where you can still restore it."
                  action="Move to Trash"
                  destructive
                  disabled={busy}
                  onconfirm={() =>
                    act("trash", { entries: [ref(entry)] }, `Moved ${shown(entry)} to the trash`)}
                />
                <Button size="sm" variant="outline" onclick={() => accept([entry])} disabled={busy}>
                  Accept
                </Button>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    </div>
  {/each}
</section>
