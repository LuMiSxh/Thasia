import { keyboard } from 'anasthasia/keyboard';

export { handleKeyHint, keyHint, mountedHint } from 'anasthasia/keyboard';

type ShortcutHandler = (event: KeyboardEvent) => void | boolean;

/** Register the tuple form shared by Thasia's shortcuts and visible hint definitions. */
export function registerShortcuts(shortcuts: Array<readonly [string, ShortcutHandler]>) {
    return keyboard.registerMany(shortcuts.map(([combo, callback]) => ({ combo, callback })));
}
