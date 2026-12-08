// Strata Sound : le cartouchier des régies, derrière le Core.
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@strata/ui/styles.css';
import './sound.css';
import { ContextMenuHost, DialogHost, Toasts, installEscape, installTooltips, setLang } from '@strata/ui';
import { App } from './App';

setLang('fr');
installTooltips();
installEscape();

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
    <Toasts />
    <DialogHost />
    <ContextMenuHost />
  </StrictMode>,
);
