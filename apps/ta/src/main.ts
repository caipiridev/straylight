import { mount } from 'svelte'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import App from './App.svelte'
import './app.css'
const target = document.getElementById('app')!
if (import.meta.env.MODE !== 'wallet' && isTauri() && getCurrentWindow().label === 'continuity') {
  void import('./Continuity.svelte').then(({ default: Continuity }) => mount(Continuity, { target }))
} else {
  mount(App, { target })
}
