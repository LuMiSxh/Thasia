<script lang="ts">
    import { wizard } from '$lib/wizard/state.svelte';
    import { loadSettings, saveSettings, applyToWizard, type Settings } from '$lib/settings';
    import {
        Badge,
        Button,
        FieldRow,
        IconButton,
        Input,
        Panel,
        PathDisplay,
        SegmentedControl,
        Toggle,
        softCollapse,
    } from 'anasthasia';
    import { uiPrefs } from '$lib/ui-prefs.svelte';
    import { onDestroy } from 'svelte';
    import { open } from '@tauri-apps/plugin-dialog';
    import { IconX } from '@tabler/icons-svelte';
    import EncodingControls from '$components/wizard/EncodingControls.svelte';

    const initial = loadSettings();
    let defaults = $state<Settings>(initial);
    let maxWidthEnabled = $state(initial.maxWidth !== null);

    let savedPulse = $state(false);
    let pulseTimer: ReturnType<typeof setTimeout> | undefined;
    let saveTimer: ReturnType<typeof setTimeout> | undefined;

    let skipInitialAutosave = true;

    onDestroy(() => {
        clearTimeout(pulseTimer);
        clearTimeout(saveTimer);
    });

    function commit() {
        if (!maxWidthEnabled) defaults.maxWidth = null;
        saveSettings(defaults);
        applyToWizard(defaults, { force: true });
        uiPrefs.showKeyHints = defaults.showKeyHints;
        wizard.createDirectory = defaults.createDirectory;
        savedPulse = true;
        clearTimeout(pulseTimer);
        pulseTimer = setTimeout(() => (savedPulse = false), 1500);
    }

    function scheduleAutosave() {
        clearTimeout(saveTimer);
        saveTimer = setTimeout(commit, 200);
    }

    // Watch the full defaults object — any nested mutation triggers a debounced save.
    $effect(() => {
        // Touch every field so the effect tracks them all.
        void [
            defaults.imageFormat,
            defaults.qualityProfile,
            defaults.container,
            defaults.direction,
            defaults.bundle,
            defaults.volumeSeparator,
            defaults.hideSingleVolume,
            defaults.createDirectory,
            defaults.maxWidth,
            defaults.forceReencode,
            defaults.cleanTones,
            defaults.colorEnhance,
            defaults.sharpen,
            defaults.autoCrop,
            defaults.cropPadding,
            defaults.moireReduction,
            defaults.einkDither,
            defaults.splitDoublePage,
            defaults.showKeyHints,
            defaults.defaultOutputDir,
            maxWidthEnabled,
        ];
        if (skipInitialAutosave) {
            skipInitialAutosave = false;
            return;
        }
        scheduleAutosave();
    });

    async function pickDefaultOutputDir() {
        const selected = await open({ directory: true, title: 'Select default output folder' });
        if (typeof selected === 'string') defaults.defaultOutputDir = selected;
    }
</script>

<svelte:window
    onkeydown={(e) => {
        if ((e.metaKey || e.ctrlKey) && e.key === 's') {
            e.preventDefault();
            clearTimeout(saveTimer);
            commit();
        }
    }}
/>

<div class="flex h-full flex-col">
    <!-- Header — title + inline saved indicator -->
    <div
        class="flex flex-shrink-0 items-baseline justify-between gap-4 border-b border-anasthasia-border px-8 py-5"
    >
        <div>
            <h1 class="text-xl font-bold">Settings</h1>
            <p class="mt-0.5 text-sm text-anasthasia-muted">Conversion defaults and interface</p>
        </div>
        {#if savedPulse}
            <Badge variant="success">Defaults saved</Badge>
        {/if}
    </div>

    <!-- Content -->
    <div class="flex flex-1 overflow-y-auto px-6 py-5">
        <div
            class="grid w-full items-start gap-4 xl:grid-cols-[minmax(20rem,0.75fr)_minmax(0,1.25fr)]"
        >
            <div class="flex flex-col gap-4">
                <Panel
                    label="Destination"
                    title="Storage defaults"
                    headingLevel={2}
                    animate={false}
                >
                    <FieldRow
                        label="Default output folder"
                        hint="Pre-filled when a new conversion starts"
                        orientation="vertical"
                    >
                        <div class="flex w-full gap-2">
                            <PathDisplay
                                class="min-w-0 flex-1"
                                value={defaults.defaultOutputDir}
                                empty="No default — choose a folder in the wizard"
                            />
                            {#if defaults.defaultOutputDir}
                                <IconButton
                                    label="Clear default output folder"
                                    variant="secondary"
                                    onclick={() => (defaults.defaultOutputDir = '')}
                                    title="Clear default"
                                >
                                    <IconX size={13} />
                                </IconButton>
                            {/if}
                            <Button variant="secondary" onclick={pickDefaultOutputDir}>
                                Browse…
                            </Button>
                        </div>
                    </FieldRow>
                </Panel>

                <Panel label="Output" title="Package defaults" headingLevel={2} animate={false}>
                    <div class="flex flex-col gap-4">
                        <FieldRow
                            label="Container"
                            hint="File format written for each output volume"
                            orientation="vertical"
                        >
                            <SegmentedControl
                                class="w-full"
                                ariaLabel="Default output container"
                                options={[
                                    { value: 'cbz', label: 'CBZ' },
                                    { value: 'epub', label: 'EPUB' },
                                    { value: 'raw', label: 'Raw' },
                                ]}
                                bind:value={defaults.container}
                            />
                        </FieldRow>

                        {#if defaults.container === 'epub'}
                            <div transition:softCollapse>
                                <FieldRow label="Reading direction">
                                    <SegmentedControl
                                        ariaLabel="Default reading direction"
                                        options={[
                                            { value: 'ltr', label: 'LTR' },
                                            { value: 'rtl', label: 'RTL' },
                                        ]}
                                        bind:value={defaults.direction}
                                    />
                                </FieldRow>
                            </div>
                        {/if}

                        <div class="border-t border-anasthasia-border pt-4">
                            <FieldRow
                                label="Volume handling"
                                hint="Keep detected volumes or merge everything"
                                orientation="vertical"
                            >
                                <SegmentedControl
                                    class="w-full"
                                    ariaLabel="Default bundling mode"
                                    options={[
                                        { value: 'auto', label: 'Detected volumes' },
                                        { value: 'flatten', label: 'Single volume' },
                                    ]}
                                    bind:value={defaults.bundle}
                                />
                            </FieldRow>
                        </div>

                        {#if defaults.bundle === 'auto'}
                            <div class="flex flex-col gap-3" transition:softCollapse>
                                <Input
                                    label="Volume separator"
                                    bind:value={defaults.volumeSeparator}
                                    hint={`Example: "Manga${defaults.volumeSeparator}1"`}
                                />
                                <Toggle
                                    bind:checked={defaults.hideSingleVolume}
                                    label="Omit the number when there is only one volume"
                                />
                            </div>
                        {/if}

                        <div class="border-t border-anasthasia-border pt-4">
                            <FieldRow
                                label="Create a subdirectory"
                                hint="Place the conversion inside a folder named after the output"
                            >
                                <Toggle
                                    bind:checked={defaults.createDirectory}
                                    aria-label="Create output subdirectory by default"
                                />
                            </FieldRow>
                        </div>
                    </div>
                </Panel>

                <Panel label="Interface" title="Desktop workspace" headingLevel={2} animate={false}>
                    <FieldRow
                        label="Keyboard hint bar"
                        hint="Show relevant shortcuts at the bottom of the window"
                    >
                        <Toggle
                            bind:checked={defaults.showKeyHints}
                            aria-label="Show keyboard hint bar"
                        />
                    </FieldRow>
                </Panel>
            </div>

            <EncodingControls
                bind:format={defaults.imageFormat}
                bind:qualityProfile={defaults.qualityProfile}
                bind:maxWidth={defaults.maxWidth}
                bind:enableMaxWidth={maxWidthEnabled}
                bind:forceReencode={defaults.forceReencode}
                bind:cleanTones={defaults.cleanTones}
                bind:colorEnhance={defaults.colorEnhance}
                bind:sharpen={defaults.sharpen}
                bind:autoCrop={defaults.autoCrop}
                bind:cropPadding={defaults.cropPadding}
                bind:moireReduction={defaults.moireReduction}
                bind:einkDither={defaults.einkDither}
                bind:splitDoublePage={defaults.splitDoublePage}
            />
        </div>
    </div>
</div>
