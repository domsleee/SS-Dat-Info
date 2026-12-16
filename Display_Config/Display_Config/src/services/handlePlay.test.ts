
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from 'bun:test';
import { clearMocks, mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { createPinia, setActivePinia } from 'pinia';
import { ref } from 'vue';
import { getTrainerSettingsFromUI, handlePlayAsync, requiresInject } from './handlePlay';
import { getDefaultTrainerUISettings, useTrainerUISettingsStore } from '../stores/trainerSettings';
import { useErrorStore } from '@/stores/errorStore';

const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');

beforeAll(() => {
  Object.defineProperty(globalThis, 'window', { value: { crypto: globalThis.crypto }, configurable: true });
});

beforeEach(() => {
  setActivePinia(createPinia());
  mockIPC(() => undefined);
});

afterEach(() => {
  clearMocks();
});

afterAll(() => {
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
  else Reflect.deleteProperty(globalThis, 'window');
});

describe('handlePlay', () => {
  test('requiresInject', () => {
    const trainerSettings = getTrainerSettingsFromUI(getDefaultTrainerUISettings().trainerSettings.value);
    trainerSettings.changeFov = false;
    expect(requiresInject(trainerSettings), 'default UI settings should be false.').toBe(false);

    const boolKeys = (Object.keys(trainerSettings) as (keyof typeof trainerSettings)[])
      .filter(key => trainerSettings[key] === false || trainerSettings[key] === true);
    const original = Object.freeze(trainerSettings);
    for (const key of boolKeys) {
      const newSettings = { ...original, [key]: true };
      expect(requiresInject(newSettings), `'${key}' should make requiresInject true`).toBe(true);
    }
  });

  test('failed TAS injection does not wedge Play by pre-injecting Display_Config_Helper', async () => {
    const calls: string[] = [];
    mockWindows('main');
    mockIPC(async command => {
      calls.push(command);
      if (command === 'run_tas_inject') {
        throw 'TAS_Helper.dll not found';
      }
    });
    const store = useTrainerUISettingsStore();
    store.trainerSettings.enableTas = true;
    store.trainerSettings.hideBlinkingR = true;
    await handlePlayAsync(ref(false));
    expect(calls).toContain('run_tas_inject');
    expect(calls).not.toContain('run_inject');
    expect(useErrorStore().error).toBe('TAS_Helper.dll not found');
  });
});
