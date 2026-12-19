<!--
  ElementLink.svelte
  Hyperlink-styled element label that focuses the field's card in the configuration editor.

  Props:
    nodeKey:     canonical node key
    elementPath: tree leaf path of the field
    label:       text shown (and used in the accessible name)
-->

<script lang="ts">
  import { configFocusStore } from '$lib/stores/configFocus.svelte';

  interface Props {
    nodeKey: string;
    elementPath: string[];
    label: string;
  }

  let { nodeKey, elementPath, label }: Props = $props();
</script>

<button
  class="element-label-link"
  onclick={() => configFocusStore.focusConfigField(nodeKey, elementPath)}
  title="Go to this field in the configuration"
  aria-label="Go to {label || 'field'} in configuration"
>{label}</button>

<style>
  .element-label-link {
    background: none;
    border: none;
    padding: 0;
    font-size: 0.78rem;
    color: #0078d4;
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 2px;
    text-align: left;
    word-break: break-word;
  }

  .element-label-link:hover {
    color: #005a9e;
  }
</style>
