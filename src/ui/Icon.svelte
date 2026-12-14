<script lang="ts" module>
  const paths = {
    down: '<path d="m5 9 7 6.500L19 9"/>',
    next: '<path d="m9 5 6.500 7L9 19"/>',
    go: '<path d="M5 12h14M13 6l6 6-6 6"/>',
    play: '<path d="M7 4.200v15.600a.6.6 0 0 0 .9.500l13-7.800a.6.6 0 0 0 0-1L7.900 3.700a.6.6 0 0 0-.9.500Z" fill="currentColor" stroke="none"/>',
    pause: '<rect x="5.500" y="4" width="4.500" height="16" rx="1" fill="currentColor" stroke="none"/><rect x="14" y="4" width="4.500" height="16" rx="1" fill="currentColor" stroke="none"/>',
    link: '<path d="M10 14a4.500 4.500 0 0 0 6.400 0l3.200-3.200a4.500 4.500 0 0 0-6.400-6.400L12 5.600"/><path d="M14 10a4.500 4.500 0 0 0-6.400 0l-3.200 3.200a4.500 4.500 0 0 0 6.400 6.400L12 18.400"/>',
    paste: '<rect x="5" y="5" width="14" height="16" rx="2.500"/><path d="M9 5.500V4.200A1.200 1.200 0 0 1 10.200 3h3.600A1.200 1.200 0 0 1 15 4.200v1.300a1 1 0 0 1-1 1h-4a1 1 0 0 1-1-1Z"/><path d="M9 12h6M9 16h4"/>',
    check: '<path d="m5 12.500 4.700 4.700L19.500 7"/>',
    close: '<path d="m6 6 12 12M18 6 6 18"/>',
    search: '<circle cx="10.500" cy="10.500" r="6.500"/><path d="m15.500 15.500 5 5"/>',
    photo: '<rect x="3.500" y="4.500" width="17" height="15" rx="2.500"/><circle cx="8.800" cy="9.800" r="1.600"/><path d="m4 17 4.800-4.200 3.200 2.700 3.700-4L20.500 16"/>',
    file: '<path d="M9 18V6l10-2v11.500"/><circle cx="6.500" cy="18" r="2.500"/><circle cx="16.500" cy="15.500" r="2.500"/>',
    folder: '<path d="M3.500 18V6.500A1.500 1.500 0 0 1 5 5h4.200l2 2.500H19A1.500 1.500 0 0 1 20.500 9v9a1.500 1.500 0 0 1-1.500 1.500H5A1.500 1.500 0 0 1 3.500 18Z"/>',
    library: '<path d="M4.500 4v16M9.500 4v16"/><path d="m14.500 5 5.200 14.500"/>',
    sort: '<path d="M7 4.500v15M3.500 16 7 19.500l3.500-3.500M17 19.500v-15M13.500 8 17 4.500 20.500 8"/>',
    save: '<path d="M12 4v11M7 10.500l5 5 5-5M5 20h14"/>',
    plus: '<path d="M12 5v14M5 12h14"/>',
    retry: '<path d="M19 12a7 7 0 1 1-2.100-5"/><path d="M19.500 3.500V8H15"/>',
    edit: '<path d="m5 19 .8-4L16 4.800a1.600 1.600 0 0 1 2.300 0l.9.900a1.600 1.600 0 0 1 0 2.300L9 18.200 5 19Z"/>',
    more: '<g fill="currentColor" stroke="none"><circle cx="5.500" cy="12" r="1.700"/><circle cx="12" cy="12" r="1.700"/><circle cx="18.500" cy="12" r="1.700"/></g>',
    trash: '<path d="M4.500 6.500h15M9.500 6V4.500A1 1 0 0 1 10.500 3.500h3a1 1 0 0 1 1 1V6M6.500 6.500l.8 12.600a1.500 1.500 0 0 0 1.500 1.400h6.400a1.500 1.500 0 0 0 1.500-1.400l.8-12.600M10.200 10.500v6M13.800 10.500v6"/>',
  }
  export type IconName = keyof typeof paths
</script>

<script lang="ts">
  let { name, size = 24 }: { name: IconName; size?: number } = $props()
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  {@html paths[name]}
</svg>
