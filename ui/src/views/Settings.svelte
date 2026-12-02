<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { setMode, setTheme, theme, userPrefersMode } from "mode-watcher";
  import { onMount } from "svelte";
  import { toast } from "svelte-sonner";

  import { Button } from "$lib/components/ui/button/index.js";
  import { Input } from "$lib/components/ui/input/index.js";
  import { Label } from "$lib/components/ui/label/index.js";
  import { Switch } from "$lib/components/ui/switch/index.js";
  import { TITLE } from "$lib/app.js";
  import { THEMES } from "$lib/themes.js";

  const MODES = [
    { id: "system", name: "System" },
    { id: "light", name: "Light" },
    { id: "dark", name: "Dark" },
  ] as const;

  type Settings = {
    status: string;
    settleMs: number;
    batchMs: number;
    paused: boolean;
    pausedUntil: number | null;
  };

  type Updates = {
    current: string;
    managed: string | null;
    automatic: boolean;
    checking: boolean;
    installing: boolean;
    available: string | null;
    checkedAt: number | null;
    error: string | null;
  };

  const DEFAULT_SETTLE = 3;
  const DEFAULT_BATCH = 2;

  let settings: Settings | null = $state(null);
  let autostart: {
    enabled: boolean;
    devBuild: boolean;
    linux: boolean;
    serviceInstalled: boolean;
  } | null = $state(null);
  let updates: Updates | null = $state(null);
  let busy = $state(false);
  /** The timing fields, in seconds. */
  let settle = $state("");
  let batch = $state("");

  async function load() {
    try {
      autostart = await invoke("autostart");
      updates = await invoke<Updates>("updates");
      settings = await invoke<Settings>("settings");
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
    } catch (failure) {
      toast.error(String(failure));
    } finally {
      busy = false;
    }
  }

  /** Milliseconds for a seconds field; `null` for the default. */
  function millis(field: string, fallback: number): number | null {
    const seconds = Number(field.trim() || fallback);
    if (!Number.isFinite(seconds) || seconds < 0) throw new Error(`${field} is not a number of seconds`);
    return seconds === fallback ? null : Math.round(seconds * 1000);
  }

  function saveTiming() {
    try {
      act(
        "set_timing",
        { settleMs: millis(settle, DEFAULT_SETTLE), batchMs: millis(batch, DEFAULT_BATCH) },
        "Saved the timing",
      );
    } catch (failure) {
      toast.error(String(failure));
    }
  }

  /** Runs an update command; its progress shows through `updates`. */
  async function update(command: string, args: Record<string, unknown> = {}) {
    try {
      await invoke(command, args);
    } catch (failure) {
      toast.error(String(failure));
    }
    await load();
  }

  const clock = (at: number) => new Date(at).toLocaleString([], { hour: "2-digit", minute: "2-digit" });

  const until = (at: number) =>
    new Date(at).toLocaleString([], { weekday: "short", hour: "2-digit", minute: "2-digit" });

  onMount(() => {
    load().then(() => {
      if (settings) {
        settle = String(settings.settleMs / 1000);
        batch = String(settings.batchMs / 1000);
      }
    });
    const stop = listen("state-changed", load);
    return () => {
      stop.then((unlisten) => unlisten());
    };
  });
</script>

<section class="space-y-6">
  <header>
    <h2 class="text-lg font-semibold">Settings</h2>
    <p class="text-muted-foreground text-sm">{settings?.status ?? "Loading…"}</p>
  </header>

  <div class="space-y-4 rounded-lg border p-4">
    <div>
      <h3 class="font-medium">Appearance</h3>
      <p class="text-muted-foreground text-sm">Saved on this machine only.</p>
    </div>
    <div class="grid grid-cols-2 gap-2 sm:grid-cols-4" role="radiogroup" aria-label="Theme">
      {#each THEMES as option (option.id)}
        {@const current = (theme.current ?? "") === option.id}
        <button
          type="button"
          role="radio"
          aria-checked={current}
          class={[
            "hover:bg-muted flex flex-col gap-2 rounded-md border p-2 text-left text-sm transition-colors",
            current && "border-primary ring-primary ring-1",
          ]}
          onclick={() => setTheme(option.id)}
        >
          <span class="flex overflow-hidden rounded-sm border">
            {#each [...option.light, ...option.dark] as colour, index (index)}
              <span class="h-4 flex-1" style:background={colour}></span>
            {/each}
          </span>
          {option.name}
        </button>
      {/each}
    </div>
    <div class="flex flex-wrap gap-2" role="radiogroup" aria-label="Mode">
      {#each MODES as option (option.id)}
        <Button
          role="radio"
          aria-checked={userPrefersMode.current === option.id}
          variant={userPrefersMode.current === option.id ? "default" : "outline"}
          size="sm"
          onclick={() => setMode(option.id)}
        >
          {option.name}
        </Button>
      {/each}
    </div>
  </div>

  <div class="space-y-3 rounded-lg border p-4">
    <div class="flex items-start justify-between gap-4">
      <div>
        <Label for="autostart" class="font-medium">Start at login</Label>
        <p class="text-muted-foreground text-sm">
          Open {TITLE} in the tray when you log in, so it keeps watching.
          {#if autostart?.linux}
            Some desktops and window managers need an extra step to run login apps.
          {/if}
        </p>
        {#if autostart?.enabled && autostart.serviceInstalled}
          <p class="text-muted-foreground mt-2 text-sm">
            {TITLE}'s background service is installed too, and also starts at login. Only one of
            them watches, whichever starts first, so you need just one: turn this off, or remove
            the service with <code class="text-xs">homekeeper service uninstall</code>.
          </p>
        {/if}
        {#if autostart?.devBuild}
          <p class="text-destructive text-xs">
            This is a development build: turning this on starts this build, not an installed app.
          </p>
        {/if}
      </div>
      <Switch
        id="autostart"
        checked={autostart?.enabled ?? false}
        disabled={busy || autostart === null}
        onCheckedChange={(enabled) =>
          act(
            "set_autostart",
            { enabled },
            enabled ? "Starts at login" : "No longer starts at login",
          )}
      />
    </div>
  </div>

  <div class="space-y-3 rounded-lg border p-4">
    <div class="flex items-start justify-between gap-4">
      <div>
        <Label for="updates" class="font-medium">Updates</Label>
        <p class="text-muted-foreground text-sm">
          {#if updates?.managed}
            {updates.managed}
          {:else}
            Look for new versions now and then, and ask before installing one.
          {/if}
        </p>
      </div>
      <Switch
        id="updates"
        checked={updates?.automatic ?? false}
        disabled={updates === null || updates.managed !== null}
        onCheckedChange={(enabled) => update("set_automatic_updates", { enabled })}
      />
    </div>
    {#if updates && !updates.managed}
      <div class="flex flex-wrap items-center gap-2 text-sm">
        {#if updates.installing}
          <span>Installing {TITLE} {updates.available}…</span>
        {:else if updates.available}
          <span class="font-medium">{TITLE} {updates.available} is available.</span>
          <Button size="sm" onclick={() => update("install_update")}>Install and restart</Button>
          <Button size="sm" variant="ghost" onclick={() => update("open_release_notes")}>What's new</Button>
        {:else}
          <span class="text-muted-foreground">
            {#if updates.checking}
              Checking…
            {:else if updates.checkedAt}
              Version {updates.current} is the latest (checked at {clock(updates.checkedAt)}).
            {:else}
              Version {updates.current}.
            {/if}
          </span>
          <Button size="sm" variant="outline" disabled={updates.checking} onclick={() => update("check_for_updates")}>
            Check now
          </Button>
        {/if}
      </div>
      {#if updates.error}
        <p class="text-destructive text-xs">{updates.error}</p>
      {/if}
    {:else if updates}
      <p class="text-muted-foreground text-sm">Version {updates.current}.</p>
    {/if}
  </div>

  <div class="space-y-3 rounded-lg border p-4">
    <div>
      <h3 class="font-medium">Alerts</h3>
      <p class="text-muted-foreground text-sm">
        {#if settings?.paused}
          Paused {settings.pausedUntil ? `until ${until(settings.pausedUntil)}` : "until you resume"}.
          New entries are still tracked and shown when the pause ends.
        {:else}
          On. Pause them while you install things or tidy up.
        {/if}
      </p>
    </div>
    <div class="flex flex-wrap gap-2">
      {#if settings?.paused}
        <Button onclick={() => act("resume", {}, "Resumed alerts")} disabled={busy}>Resume</Button>
      {:else}
        <Button variant="outline" onclick={() => act("pause", { minutes: 30 }, "Paused for 30 minutes")} disabled={busy}>
          Pause 30 minutes
        </Button>
        <Button variant="outline" onclick={() => act("pause", { minutes: 60 }, "Paused for an hour")} disabled={busy}>
          Pause 1 hour
        </Button>
        <Button variant="outline" onclick={() => act("pause", { minutes: null }, "Paused until you resume")} disabled={busy}>
          Pause until I resume
        </Button>
      {/if}
    </div>
  </div>

  <form
    class="space-y-3 rounded-lg border p-4"
    onsubmit={(event) => {
      event.preventDefault();
      saveTiming();
    }}
  >
    <div>
      <h3 class="font-medium">Timing</h3>
      <p class="text-muted-foreground text-sm">
        Saved in the config. Leave a field empty for its default.
      </p>
    </div>
    <div class="grid gap-3 sm:grid-cols-2">
      <div class="space-y-1">
        <Label for="settle">Settle delay, in seconds</Label>
        <Input id="settle" bind:value={settle} inputmode="decimal" placeholder={String(DEFAULT_SETTLE)} />
        <p class="text-muted-foreground text-xs">How long a new entry must exist before it counts, so files that appear and vanish at once are ignored.</p>
      </div>
      <div class="space-y-1">
        <Label for="batch">Batch window, in seconds</Label>
        <Input id="batch" bind:value={batch} inputmode="decimal" placeholder={String(DEFAULT_BATCH)} />
        <p class="text-muted-foreground text-xs">New entries arriving within this window share one notification.</p>
      </div>
    </div>
    <Button type="submit" variant="outline" disabled={busy}>Save</Button>
  </form>
</section>
