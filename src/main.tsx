import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'
import { LangProvider } from './i18n'
import { initStorage } from './storage'

// the stores are read once up front (see storage.ts), so the first render already has the saved language
void initStorage().then(() =>
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <LangProvider>
        <App />
      </LangProvider>
    </StrictMode>,
  ),
)
