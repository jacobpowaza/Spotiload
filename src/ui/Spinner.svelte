<script lang="ts">
  let { size = 20 }: { size?: number } = $props()
</script>

<span role="status" aria-label="Loading" style:width="{size}px" style:height="{size}px"></span>

<style>
  span {
    display: inline-block; flex: none; border-radius: 50%;
    border: 2.5px solid currentColor; border-right-color: transparent;
    animation: spin 0.8s linear infinite;
  }
</style>
