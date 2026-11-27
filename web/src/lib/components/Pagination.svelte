<script lang="ts">
  /** 分页条：上一页 / 页码摘要 / 下一页，支持每页条数切换。 */
  import Icon from './Icon.svelte';

  interface Props {
    page: number;
    totalPages: number;
    total: number;
    perPage?: number;
    perPageOptions?: number[];
    disabled?: boolean;
    onpage: (page: number) => void;
    onperpage?: (perPage: number) => void;
  }

  let {
    page,
    totalPages,
    total,
    perPage = 20,
    perPageOptions = [20, 50, 100],
    disabled = false,
    onpage,
    onperpage
  }: Props = $props();

  const maxPage = $derived(Math.max(1, totalPages));
</script>

<div class="os-pager">
  <span class="os-pager__info">共 {total} 条 · 第 {page} / {maxPage} 页</span>
  <div class="os-pager__actions">
    {#if onperpage}
      <label class="os-pager__per">
        <span>每页</span>
        <select
          class="os-select os-select--xs"
          value={String(perPage)}
          {disabled}
          onchange={(event) => onperpage?.(Number(event.currentTarget.value))}
        >
          {#each perPageOptions as option (option)}
            <option value={String(option)}>{option}</option>
          {/each}
        </select>
      </label>
    {/if}
    <button
      type="button"
      class="os-btn os-btn--secondary os-btn--sm"
      disabled={disabled || page <= 1}
      onclick={() => onpage(page - 1)}
    >
      <Icon name="chevronLeft" size={15} />
      上一页
    </button>
    <button
      type="button"
      class="os-btn os-btn--secondary os-btn--sm"
      disabled={disabled || page >= maxPage}
      onclick={() => onpage(page + 1)}
    >
      下一页
      <Icon name="chevronRight" size={15} />
    </button>
  </div>
</div>
