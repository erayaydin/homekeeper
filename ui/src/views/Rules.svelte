<script lang="ts">
  import XIcon from "@lucide/svelte/icons/x";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { toast } from "svelte-sonner";

  import { Button } from "$lib/components/ui/button/index.js";
  import { Input } from "$lib/components/ui/input/index.js";

  import Baseline from "./Baseline.svelte";

  type Rules = {
    global: string[];
    folders: { root: string; rootShown: string; rules: string[] }[];
  };

  let rules: Rules = $state({ global: [], folders: [] });
  let busy = $state(false);
  /** The rule being typed per card: by folder, `""` for every folder. */
  let drafts: Record<string, string> = $state({});

  async function load() {
    try {
      rules = await invoke<Rules>("rules");
    } catch (failure) {
      toast.error(String(failure));
    }
  }

  async function act(command: string, args: Record<string, unknown>, done: string) {
    busy = true;
    try {
      await invoke(command, args);
      toast.success(done);
      await load();
      return true;
    } catch (failure) {
      toast.error(String(failure));
      return false;
    } finally {
      busy = false;
    }
  }

  async function add(root: string | null) {
    const key = root ?? "";
    const rule = (drafts[key] ?? "").trim();
    if (!rule) return;
    if (await act("allow", { root, rule }, `Allowed ${rule}`)) drafts[key] = "";
  }

  const remove = (root: string | null, rule: string) =>
    act("remove_rule", { root, rule }, `Removed ${rule}`);

  onMount(() => {
    load();
    const stop = listen("state-changed", load);
    return () => {
      stop.then((unlisten) => unlisten());
    };
  });
</script>

{#snippet card(title: string, hint: string, root: string | null, list: string[])}
  <div class="space-y-3 rounded-lg border p-4">
    <div>
      <h3 class="font-mono text-sm font-medium">{title}</h3>
      <p class="text-muted-foreground text-sm">{hint}</p>
    </div>
    {#if list.length === 0}
      <p class="text-muted-foreground text-sm">No rules.</p>
    {:else}
      <ul class="flex flex-wrap gap-2">
        {#each list as rule (rule)}
          <li class="bg-muted flex items-center gap-1 rounded-md py-0.5 pr-0.5 pl-2 font-mono text-sm">
            {rule}
            <Button
              size="icon-xs"
              variant="ghost"
              aria-label={`Remove ${rule}`}
              onclick={() => remove(root, rule)}
              disabled={busy}
            >
              <XIcon />
            </Button>
          </li>
        {/each}
      </ul>
    {/if}
    <form
      class="flex gap-2"
      onsubmit={(event) => {
        event.preventDefault();
        add(root);
      }}
    >
      <Input
        bind:value={drafts[root ?? ""]}
        class="font-mono"
        placeholder="*.log, .cache, /Downloads/**/*.part"
        aria-label={`New rule for ${title}`}
      />
      <Button type="submit" variant="outline" disabled={busy}>Add</Button>
    </form>
    {#if root !== null}
      <Baseline {root} />
    {/if}
  </div>
{/snippet}

<section class="space-y-6">
  <header>
    <h2 class="text-lg font-semibold">Rules</h2>
    <p class="text-muted-foreground text-sm">
      Allowed entries, in .gitignore syntax and relative to each folder. Rules live in the config,
      so they apply on every machine.
    </p>
  </header>

  {@render card("Every folder", "Apply to all watched folders.", null, rules.global)}
  {#each rules.folders as folder (folder.root)}
    {@render card(folder.rootShown, "Apply to this folder only.", folder.root, folder.rules)}
  {/each}
</section>
