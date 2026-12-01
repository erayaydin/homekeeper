<script lang="ts">
  import { ModeWatcher } from "mode-watcher";

  import { Toaster } from "$lib/components/ui/sonner/index.js";
  import * as Tabs from "$lib/components/ui/tabs/index.js";

  import Activity from "./views/Activity.svelte";
  import Folders from "./views/Folders.svelte";
  import Pending from "./views/Pending.svelte";
  import Rules from "./views/Rules.svelte";
  import Settings from "./views/Settings.svelte";
</script>

<ModeWatcher defaultMode="system" />
<Toaster />

<main class="mx-auto max-w-3xl p-6">
  <Tabs.Root value="pending" class="gap-6">
    <Tabs.List>
      <Tabs.Trigger value="pending">Pending</Tabs.Trigger>
      <Tabs.Trigger value="folders">Folders</Tabs.Trigger>
      <Tabs.Trigger value="rules">Rules</Tabs.Trigger>
      <Tabs.Trigger value="activity">Activity</Tabs.Trigger>
      <Tabs.Trigger value="settings">Settings</Tabs.Trigger>
    </Tabs.List>
    <Tabs.Content value="pending"><Pending /></Tabs.Content>
    <Tabs.Content value="folders"><Folders /></Tabs.Content>
    <Tabs.Content value="rules"><Rules /></Tabs.Content>
    <Tabs.Content value="activity"><Activity /></Tabs.Content>
    <Tabs.Content value="settings"><Settings /></Tabs.Content>
  </Tabs.Root>
</main>
