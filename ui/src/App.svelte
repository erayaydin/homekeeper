<script lang="ts">
  import Folders from "./views/Folders.svelte";
  import Pending from "./views/Pending.svelte";

  const views = { pending: "Pending", folders: "Folders" } as const;
  let view: keyof typeof views = $state("pending");
</script>

<main>
  <nav>
    {#each Object.entries(views) as [id, label] (id)}
      <button
        class:current={view === id}
        aria-current={view === id ? "page" : undefined}
        onclick={() => (view = id as keyof typeof views)}
      >
        {label}
      </button>
    {/each}
  </nav>

  {#if view === "pending"}
    <Pending />
  {:else}
    <Folders />
  {/if}
</main>

<style>
  main {
    max-width: 48rem;
    margin: 0 auto;
    padding: 1.5rem 2rem;
  }

  nav {
    display: flex;
    gap: 0.25rem;
    margin-bottom: 1.5rem;
    border-bottom: 1px solid var(--line);
  }

  nav button {
    border: none;
    border-bottom: 2px solid transparent;
    border-radius: 0;
    color: var(--muted);
    padding: 0.5rem 0.75rem;
  }

  nav button.current {
    border-bottom-color: var(--accent);
    color: var(--text);
  }
</style>
