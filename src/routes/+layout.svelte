<script lang="ts">
    import 'anasthasia/bootstrap';
    import '../app.css';
    import { onMount } from 'svelte';
    import { goto } from '$app/navigation';
    import { resolve } from '$app/paths';
    import { page } from '$app/state';
    import Sidebar from '$components/Sidebar.svelte';
    import { theme } from 'anasthasia';
    import { KeyHintBar, keyboard } from 'anasthasia/keyboard';
    import { mountedHint, registerShortcuts } from '$lib/keyhint.svelte';
    import { sidebar } from '$lib/sidebar/state.svelte';
    import { wizard } from '$lib/wizard/state.svelte';
    import { applyUiPrefs, loadSettings } from '$lib/settings';
    import { uiPrefs } from '$lib/ui-prefs.svelte';

    let { children } = $props();

    type AppRoute = '/' | '/convert' | '/discover' | '/settings';
    type NavRoute = { combo: string; label: string; route: AppRoute };

    const navRoutes: NavRoute[] = [
        { combo: '1', label: 'Home', route: '/' },
        { combo: '2', label: 'Convert', route: '/convert' },
        { combo: '3', label: 'Discover', route: '/discover' },
        { combo: '4', label: 'Settings', route: '/settings' },
    ];

    let primaryModifier = $state<'meta' | 'ctrl'>('meta');
    const primaryCombo = (key: string) => `${primaryModifier}+${key}`;
    const globalCombos = (key: string) => [`meta+${key}`, `ctrl+${key}`];

    let navHints = $derived(
        wizard.converting
            ? ([[primaryCombo('b'), 'Sidebar']] as [string, string][])
            : (
                  navRoutes
                      .filter(({ route }) =>
                          route === '/'
                              ? page.url.pathname !== '/'
                              : !page.url.pathname.startsWith(route)
                      )
                      .map(({ combo, label }) => [primaryCombo(combo), label]) as [string, string][]
              ).concat([[primaryCombo('b'), 'Sidebar']])
    );

    onMount(() => {
        theme.init();
        applyUiPrefs(loadSettings());
        primaryModifier = navigator.platform.startsWith('Mac') ? 'meta' : 'ctrl';

        const unmount = keyboard.mount();
        const cleanup = registerShortcuts([
            ...navRoutes.flatMap(({ combo, route }) =>
                globalCombos(combo).map(
                    (registeredCombo) =>
                        [
                            registeredCombo,
                            (event: KeyboardEvent) => {
                                if (wizard.converting) return false;
                                event.preventDefault();
                                goto(resolve(route));
                                return true;
                            },
                        ] as const
                )
            ),
        ]);

        const handleGlobalKeydown = (event: KeyboardEvent) => {
            if (
                !event.repeat &&
                (event.metaKey || event.ctrlKey) &&
                !event.altKey &&
                !event.shiftKey &&
                event.key.toLowerCase() === 'b'
            ) {
                event.preventDefault();
                sidebar.toggle();
            }
        };
        window.addEventListener('keydown', handleGlobalKeydown);

        return () => {
            window.removeEventListener('keydown', handleGlobalKeydown);
            unmount();
            cleanup();
            theme.destroy();
        };
    });
</script>

<div
    class="flex h-screen flex-col overflow-hidden bg-anasthasia-bg text-anasthasia-text"
    use:mountedHint={navHints}
>
    <!-- macOS title bar: sits behind traffic lights, draggable -->
    <div
        class="titlebar relative z-[110] h-8 shrink-0 border-b border-anasthasia-border bg-anasthasia-surface"
        data-tauri-drag-region
    ></div>

    <div class="flex flex-1 overflow-hidden">
        <Sidebar />
        <main class="flex flex-1 flex-col overflow-hidden">
            <div class="flex-1 overflow-auto">
                {@render children()}
            </div>
            <KeyHintBar visible={uiPrefs.showKeyHints} />
        </main>
    </div>
</div>
