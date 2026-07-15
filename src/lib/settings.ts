import {
    wizard,
    type ColorEnhanceMode,
    type QualityProfile,
    type SharpenMode,
} from '$lib/wizard/state.svelte';
import { uiPrefs } from '$lib/ui-prefs.svelte';

const STORAGE_KEY = 'thasia:settings';

export type Settings = {
    imageFormat: 'avif' | 'webp' | 'original';
    qualityProfile: QualityProfile;
    container: 'cbz' | 'epub' | 'raw';
    direction: 'ltr' | 'rtl';
    bundle: 'auto' | 'flatten';
    volumeSeparator: string;
    hideSingleVolume: boolean;
    createDirectory: boolean;
    maxWidth: number | null;
    forceReencode: boolean;
    cleanTones: boolean;
    colorEnhance: ColorEnhanceMode;
    sharpen: SharpenMode;
    autoCrop: boolean;
    cropPadding: number;
    moireReduction: boolean;
    einkDither: boolean;
    splitDoublePage: boolean;
    showKeyHints: boolean;
    /** Pre-filled in the wizard setup step. Empty = no default. */
    defaultOutputDir: string;
};

export const DEFAULT_SETTINGS: Settings = {
    imageFormat: 'avif',
    qualityProfile: 'high',
    container: 'cbz',
    direction: 'ltr',
    bundle: 'auto',
    volumeSeparator: ' - ',
    hideSingleVolume: false,
    createDirectory: false,
    maxWidth: null,
    forceReencode: false,
    cleanTones: false,
    colorEnhance: 'off',
    sharpen: 'off',
    autoCrop: false,
    cropPadding: 0,
    moireReduction: false,
    einkDither: false,
    splitDoublePage: false,
    showKeyHints: true,
    defaultOutputDir: '',
};

export function loadSettings(): Settings {
    if (typeof localStorage === 'undefined') return { ...DEFAULT_SETTINGS };
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { ...DEFAULT_SETTINGS };
    try {
        return sanitizeSettings(JSON.parse(raw));
    } catch {
        return { ...DEFAULT_SETTINGS };
    }
}

function sanitizeSettings(value: unknown): Settings {
    const raw =
        typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {};
    const oneOf = <T extends string>(candidate: unknown, values: readonly T[], fallback: T): T =>
        typeof candidate === 'string' && values.includes(candidate as T)
            ? (candidate as T)
            : fallback;
    const bool = (candidate: unknown, fallback: boolean) =>
        typeof candidate === 'boolean' ? candidate : fallback;
    const text = (candidate: unknown, fallback: string) =>
        typeof candidate === 'string' ? candidate : fallback;
    const integer = (candidate: unknown, fallback: number, min: number, max: number) =>
        typeof candidate === 'number' && Number.isFinite(candidate)
            ? Math.min(max, Math.max(min, Math.round(candidate)))
            : fallback;
    const maxWidth =
        raw.maxWidth === null
            ? null
            : typeof raw.maxWidth === 'number' && Number.isFinite(raw.maxWidth)
              ? Math.min(4000, Math.max(400, Math.round(raw.maxWidth)))
              : DEFAULT_SETTINGS.maxWidth;
    const imageFormat = oneOf(
        raw.imageFormat,
        ['avif', 'webp', 'original'],
        DEFAULT_SETTINGS.imageFormat
    );
    const original = imageFormat === 'original';
    const einkDither = original ? false : bool(raw.einkDither, DEFAULT_SETTINGS.einkDither);

    return {
        imageFormat,
        qualityProfile: oneOf(
            raw.qualityProfile,
            ['high', 'balanced', 'compact'],
            DEFAULT_SETTINGS.qualityProfile
        ),
        container: oneOf(raw.container, ['cbz', 'epub', 'raw'], DEFAULT_SETTINGS.container),
        direction: oneOf(raw.direction, ['ltr', 'rtl'], DEFAULT_SETTINGS.direction),
        bundle: oneOf(raw.bundle, ['auto', 'flatten'], DEFAULT_SETTINGS.bundle),
        volumeSeparator: text(raw.volumeSeparator, DEFAULT_SETTINGS.volumeSeparator),
        hideSingleVolume: bool(raw.hideSingleVolume, DEFAULT_SETTINGS.hideSingleVolume),
        createDirectory: bool(raw.createDirectory, DEFAULT_SETTINGS.createDirectory),
        maxWidth: original ? null : maxWidth,
        forceReencode: original ? false : bool(raw.forceReencode, DEFAULT_SETTINGS.forceReencode),
        cleanTones: original ? false : bool(raw.cleanTones, DEFAULT_SETTINGS.cleanTones),
        colorEnhance:
            original || einkDither
                ? 'off'
                : oneOf(
                      raw.colorEnhance,
                      ['off', 'mild', 'balanced', 'strong'],
                      DEFAULT_SETTINGS.colorEnhance
                  ),
        sharpen: original ? 'off' : oneOf(raw.sharpen, ['off', 'mild'], DEFAULT_SETTINGS.sharpen),
        autoCrop: original ? false : bool(raw.autoCrop, DEFAULT_SETTINGS.autoCrop),
        cropPadding: original ? 0 : integer(raw.cropPadding, DEFAULT_SETTINGS.cropPadding, 0, 200),
        moireReduction: original
            ? false
            : bool(raw.moireReduction, DEFAULT_SETTINGS.moireReduction),
        einkDither,
        splitDoublePage: original
            ? false
            : bool(raw.splitDoublePage, DEFAULT_SETTINGS.splitDoublePage),
        showKeyHints: bool(raw.showKeyHints, DEFAULT_SETTINGS.showKeyHints),
        defaultOutputDir: text(raw.defaultOutputDir, DEFAULT_SETTINGS.defaultOutputDir),
    };
}

export function saveSettings(settings: Settings): void {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
}

/** Copy persisted settings into the wizard store (skips fields the user already touched). */
export function applyToWizard(settings: Settings, opts: { force?: boolean } = {}): void {
    const force = opts.force ?? false;
    if (force || !wizard.sourcePath) {
        wizard.selectImageFormat(settings.imageFormat);
        wizard.qualityProfile = settings.qualityProfile;
        wizard.container = settings.container;
        wizard.direction = settings.direction;
        wizard.bundle = settings.bundle;
        wizard.volumeSeparator = settings.volumeSeparator;
        wizard.hideSingleVolume = settings.hideSingleVolume;
        wizard.createDirectory = settings.createDirectory;
        wizard.maxWidth = settings.maxWidth;
        wizard.forceReencode = settings.forceReencode;
        wizard.cleanTones = settings.cleanTones;
        wizard.colorEnhance = settings.colorEnhance;
        wizard.sharpen = settings.sharpen;
        wizard.autoCrop = settings.autoCrop;
        wizard.cropPadding = settings.cropPadding;
        wizard.moireReduction = settings.moireReduction;
        wizard.einkDither = settings.einkDither;
        wizard.splitDoublePage = settings.splitDoublePage;
    }
    // Output dir: only set if empty, regardless of force (don't clobber user's manual pick).
    if (!wizard.outputDir && settings.defaultOutputDir) {
        wizard.outputDir = settings.defaultOutputDir;
    }
}

/** Apply just the UI prefs (keyhint bar). Safe to call on every page. */
export function applyUiPrefs(settings: Settings): void {
    uiPrefs.showKeyHints = settings.showKeyHints;
}
