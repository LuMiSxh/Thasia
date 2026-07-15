import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig, loadEnv } from 'vite';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig(({ mode }) => {
    const host = loadEnv(mode, '.', '').TAURI_DEV_HOST;
    return {
        plugins: [sveltekit(), tailwindcss()],
        clearScreen: false,
        build: {
            rolldownOptions: {
                checks: { pluginTimings: false },
            },
        },
        server: {
            port: 1421,
            strictPort: true,
            host: host || false,
            hmr: host ? { protocol: 'ws', host, port: 1422 } : undefined,
            watch: { ignored: ['**/src-tauri/**'] },
        },
    };
});
