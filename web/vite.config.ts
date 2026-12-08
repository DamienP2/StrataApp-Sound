// L'interface de Strata Sound. `npm run dev` : avec strata-sound lancé à côté (SOUND, sinon
// http://127.0.0.1:8106). `npm run build` : dist/, embarqué dans le binaire strata-sound.
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

const sound = process.env.SOUND ?? 'http://127.0.0.1:8106';

export default defineConfig({
  plugins: [react()],
  resolve: { dedupe: ['react', 'react-dom', 'zustand', 'lucide-react'] },
  build: { assetsDir: 'assets' },
  server: { proxy: { '/api': { target: sound, ws: true } } },
});
