import { commands, type DiscoverySettings } from '$types/bindings';
import { formatAppError } from '$lib/errors';

export const DEFAULT_DISCOVERY_SETTINGS: DiscoverySettings = {
    enabled: false,
    installedVersion: null,
    autoStart: false,
    lastUpdateCheck: null,
    downloadDir: null,
    extensionStores: ['https://github.com/keiyoushi/extensions/raw/repo/index.pb'],
};

export async function loadDiscoverySettings(): Promise<DiscoverySettings> {
    const result = await commands.getDiscoverySettings();
    if (result.status === 'error') throw new Error(formatAppError(result.error));
    return { ...DEFAULT_DISCOVERY_SETTINGS, ...result.data };
}

export async function saveDiscoverySettings(settings: DiscoverySettings): Promise<void> {
    const result = await commands.setDiscoverySettings(settings);
    if (result.status === 'error') throw new Error(formatAppError(result.error));
    if (typeof window !== 'undefined') {
        window.dispatchEvent(new CustomEvent('thasia:discovery-settings-changed'));
    }
}

export function canShowDiscover(settings: DiscoverySettings): boolean {
    return settings.enabled && settings.installedVersion !== null;
}
