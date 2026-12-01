<script lang="ts">
  import type { Component, Snippet } from "svelte";

  type Props = {
    icon: Component;
    title: string;
    text?: string;
    /** An action below the text, such as a button. */
    children?: Snippet;
  };

  let { icon: Icon, title, text, children }: Props = $props();
</script>

<div class="flex flex-col items-center gap-2 rounded-lg border border-dashed px-6 py-12 text-center">
  <Icon class="text-muted-foreground size-8" />
  <p class="font-medium">{title}</p>
  {#if text}
    <p class="text-muted-foreground max-w-sm text-sm">{text}</p>
  {/if}
  {#if children}
    <div class="mt-2">{@render children()}</div>
  {/if}
</div>
