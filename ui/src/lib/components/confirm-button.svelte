<script lang="ts">
  import * as AlertDialog from "$lib/components/ui/alert-dialog/index.js";
  import { buttonVariants, type ButtonVariant } from "$lib/components/ui/button/index.js";

  type Props = {
    /** The button's text. */
    label: string;
    title: string;
    description: string;
    /** The confirming button's text. */
    action: string;
    variant?: ButtonVariant;
    destructive?: boolean;
    disabled?: boolean;
    onconfirm: () => void;
  };

  let {
    label,
    title,
    description,
    action,
    variant = "outline",
    destructive = false,
    disabled = false,
    onconfirm,
  }: Props = $props();

  let open = $state(false);

  function confirm() {
    open = false;
    onconfirm();
  }
</script>

<AlertDialog.Root bind:open>
  <AlertDialog.Trigger class={buttonVariants({ variant, size: "sm" })} {disabled}>
    {label}
  </AlertDialog.Trigger>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>{title}</AlertDialog.Title>
      <AlertDialog.Description>{description}</AlertDialog.Description>
    </AlertDialog.Header>
    <AlertDialog.Footer>
      <AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
      <AlertDialog.Action variant={destructive ? "destructive" : "default"} onclick={confirm}>
        {action}
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
