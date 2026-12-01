<script lang="ts">
  import { ModeWatcher } from "mode-watcher";

  import { Toaster } from "$lib/components/ui/sonner/index.js";
  import * as Tabs from "$lib/components/ui/tabs/index.js";

  import Folders from "./views/Folders.svelte";
  import Pending from "./views/Pending.svelte";
  import Rules from "./views/Rules.svelte";
</script>

<ModeWatcher defaultMode="system" />
<Toaster />

<main class="mx-auto max-w-3xl p-6">
  <Tabs.Root value="pending" class="gap-6">
    <Tabs.List>
      <Tabs.Trigger value="pending">Pending</Tabs.Trigger>
      <Tabs.Trigger value="folders">Folders</Tabs.Trigger>
      <Tabs.Trigger value="rules">Rules</Tabs.Trigger>
    </Tabs.List>
    <Tabs.Content value="pending"><Pending /></Tabs.Content>
    <Tabs.Content value="folders"><Folders /></Tabs.Content>
    <Tabs.Content value="rules"><Rules /></Tabs.Content>
  </Tabs.Root>
</main>
