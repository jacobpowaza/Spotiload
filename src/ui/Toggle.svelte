<script lang="ts">
  import { device } from '../lib/api'

  let { label, hint, checked, onchange }: { label: string; hint: string; checked: boolean; onchange: (on: boolean) => void } = $props()
</script>

<label>
  <span><span class="line">{label}</span><span class="small dim line">{hint}</span></span>
  <input type="checkbox" role="switch" aria-label={label} {checked} onchange={(e) => { device.haptic('select'); onchange(e.currentTarget.checked) }} />
</label>

<style>
  label { display: flex; align-items: center; justify-content: space-between; gap: 16px; padding: 12px 16px; }
  .line { display: block; }
  input { appearance: none; -webkit-appearance: none; flex: none; width: 51px; height: 31px; border-radius: 16px; background: #4a4a4a; position: relative; transition: background-color 0.2s; }
  input::after { content: ''; position: absolute; top: 2px; left: 2px; width: 27px; height: 27px; border-radius: 50%; background: #fff; box-shadow: 0 2px 6px rgb(0 0 0 / 0.25); transition: transform 0.22s cubic-bezier(0.3, 0.7, 0.3, 1); }
  input:checked { background: var(--accent); }
  input:checked::after { transform: translateX(20px); }
  input:focus-visible { outline: 2px solid #fff; outline-offset: 2px; }
</style>
