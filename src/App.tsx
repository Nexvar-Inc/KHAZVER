import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import {
  Archive, Bell, BookOpen, DatabaseBackup, FileText, FolderKanban, HardDrive, House,
  ArrowLeft, Lightbulb, Menu, Plus, RefreshCcw, Search, Settings, ShieldCheck, X, type LucideIcon,
} from 'lucide-react';
import appIcon from '../assets/brand/generated/app-icon.png';
import splash from '../assets/brand/generated/splash.png';
import { api, type Page, type Route } from './api';
import { DashboardView } from './Dashboard';
import { DocumentsView } from './Documents';
import { ProjectsView } from './Projects';
import { ArchiveView, BackupsView, IdeasView, RemindersView, SettingsView } from './Records';
import { SyncView } from './Sync';
import { BRAND } from './brand';
import { paintRuneTheme, readRuneTheme, RUNES, saveRuneTheme, type RuneTheme } from './runeTheme';
import { Empty, Failure, Modal, Row, UIContext, useData, useUI } from './ui';

const menu: { page: Page; label: string; icon: LucideIcon }[] = [
  { page:'home', label:'Главная панель', icon:House },
  { page:'notes', label:'Заметки', icon:FileText },
  { page:'reminders', label:'Напоминания', icon:Bell },
  { page:'projects', label:'Проекты', icon:FolderKanban },
  { page:'ideas', label:'Банк идей', icon:Lightbulb },
  { page:'knowledge', label:'База знаний', icon:BookOpen },
  { page:'archive', label:'Архив', icon:Archive },
  { page:'settings', label:'Настройки', icon:Settings },
  { page:'backups', label:'Резервные копии', icon:DatabaseBackup },
  { page:'sync', label:'Синхронизация', icon:RefreshCcw },
];

function PageContent({ page, rune, onRuneChange }: { page: Page; rune: RuneTheme; onRuneChange: (rune: RuneTheme) => void }) {
  switch (page) {
    case 'home': return <DashboardView rune={rune} onRuneChange={onRuneChange}/>;
    case 'notes': return <DocumentsView kind="note"/>;
    case 'knowledge': return <DocumentsView kind="knowledge"/>;
    case 'reminders': return <RemindersView/>;
    case 'projects': return <ProjectsView/>;
    case 'ideas': return <IdeasView/>;
    case 'archive': return <ArchiveView/>;
    case 'settings': return <SettingsView/>;
    case 'backups': return <BackupsView/>;
    case 'sync': return <SyncView/>;
  }
}

export function App() {
  const [rune, setRune] = useState(readRuneTheme);
  const [route, setRoute] = useState<Route>({ page:'home' });
  const [revision, change] = useState(0);
  const [reminderRevision, updateReminders] = useState(0);
  const [ready, setReady] = useState(false);
  const [mobile, setMobile] = useState(false);
  const [moreOpen, more] = useState(false);
  const [failed, setFailed] = useState('');
  const [searchOpen, search] = useState(false);
  const [quickOpen, quick] = useState(false);
  const [toast, setToast] = useState<{ message: string; error: boolean }>();
  const activeGuard = useRef<(() => Promise<boolean>) | null>(null);
  const main = useRef<HTMLElement>(null);
  const banner = useRef<HTMLDivElement>(null);
  const chosen = menu.find(item => item.page === route.page)!;
  const changeRune = useCallback((theme: RuneTheme) => {
    saveRuneTheme(theme);
    setRune(theme);
  }, []);
  const notice = useCallback((message: string, error = false) => setToast({ message, error }), []);
  const changed = useCallback(() => change(value => value + 1), []);
  const guard = useCallback((fn: () => Promise<boolean>) => {
    activeGuard.current = fn;
    return () => { if (activeGuard.current === fn) activeGuard.current = null; };
  }, []);
  const navigate = useCallback(async (next: Route) => {
    if (activeGuard.current && !await activeGuard.current()) {
      notice('Дождитесь завершения текущего сохранения.', true);
      return false;
    }
    if (!mobile) await api('syncReady',{ ready: next.page === 'home' || next.page === 'sync' }).catch(() => undefined);
    setRoute(next);
    return true;
  }, [notice,mobile]);
  const boot = useCallback(() => {
    setFailed('');
    const started = performance.now();
    api('settings',{}).then(settings => {
      setMobile(settings.mobile);
      window.setTimeout(() => setReady(true), Math.max(0,300 - (performance.now() - started)));
    }).catch(error => setFailed(String(error)));
  }, []);

  useLayoutEffect(() => { paintRuneTheme(rune); }, [rune]);
  useEffect(boot, [boot]);
  useEffect(() => { main.current?.scrollTo(0,0); }, [route.page]);
  useEffect(() => {
    if (!toast) return;
    banner.current?.showPopover?.();
    const timeout = window.setTimeout(() => setToast(undefined), toast.error ? 9000 : 4500);
    return () => { window.clearTimeout(timeout); };
  }, [toast]);
  useEffect(() => {
    let active = true;
    const unlisten: UnlistenFn[] = [];
    const track = (listener: Promise<UnlistenFn>) => {
      listener.then(stop => { if (active) unlisten.push(stop); else stop(); }).catch(() => undefined);
    };
    track(listen<boolean>('nexus-close', event => {
      void (async () => {
        if (activeGuard.current && !await activeGuard.current()) {
          notice('Дождитесь завершения записи данных перед закрытием.', true);
          return;
        }
        await api('finishClose',{ exit:event.payload });
      })().catch(error => notice(String(error),true));
    }));
    track(listen('nexus-reminders', () => updateReminders(value => value + 1)));
    track(listen('nexus-synced', changed));
    track(listen('nexus-navigate', () => { void navigate({ page:'reminders' }); }));
    const key = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault(); search(true);
      }
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
        event.preventDefault(); void activeGuard.current?.();
      }
    };
    window.addEventListener('keydown',key);
    return () => { active = false; unlisten.forEach(stop => stop()); window.removeEventListener('keydown',key); };
  }, [navigate,notice,changed]);

  if (!ready) return <main className="launch-screen" data-rune={rune}>
    <img src={rune === 'alan' ? RUNES.alan.image : splash} alt={`Руна ${RUNES[rune].name}`}/>
    <div className="launch-title"><strong>{BRAND.name}</strong><span>Открываем рабочее пространство</span></div>
    {failed && <Failure message={failed} retry={boot}/>}
  </main>;
  return <UIContext.Provider value={{ route,mobile,navigate,notice,guard,changed,revision,reminderRevision }}>
    <div className="app-shell">
      <aside className="sidebar">
        <button className="wordmark" aria-label="Открыть главную панель" onClick={() => void navigate({ page:'home' })}>
          <img src={rune === 'alan' ? RUNES.alan.image : appIcon} alt="" data-rune={rune}/>
          <span>{BRAND.name}<small>{BRAND.subtitle}</small></span>
        </button>
        <nav aria-label={`Разделы ${BRAND.name}`}>
          {menu.map(({ page,label,icon: Icon }, index) => <button className={`nav-item ${page === route.page ? 'selected' : ''} ${index === 6 ? 'nav-break' : ''}`}
            aria-current={page === route.page ? 'page' : undefined} key={page}
            onClick={() => void navigate({ page })}><Icon size={18} strokeWidth={1.8}/><span>{label}</span></button>)}
        </nav>
        <div className="sidebar-foot"><HardDrive size={15}/><span>Локальное хранилище</span><i aria-hidden="true"/></div>
      </aside>
      <div className="workspace">
        <header className="topbar">
          <div className="breadcrumb">
            {route.id && <button className="icon-button phone-back" aria-label="К списку" onClick={() => void navigate({page:route.page})}><ArrowLeft size={18}/></button>}
            <chosen.icon size={16}/><span>{chosen.label}</span>
          </div>
          <div className="actions">
            <button className="global-search" aria-label="Поиск по базе знаний" onClick={() => search(true)}><Search size={16}/><span>Поиск по базе знаний</span><kbd>Ctrl K</kbd></button>
            <button className="button create-trigger" onClick={() => quick(true)}><Plus size={17}/>Создать</button>
          </div>
        </header>
        <main ref={main} className="workspace-scroll" id="workspace"><div className="workspace-content">
          <PageContent key={route.page} page={route.page} rune={rune} onRuneChange={changeRune}/>
        </div></main>
      </div>
      <nav className="phone-nav" aria-label="Разделы на телефоне">
        {menu.slice(0,4).map(({ page,label,icon:Icon }) => <button key={page} className={page === route.page ? 'selected' : ''}
          aria-current={page === route.page ? 'page' : undefined} onClick={() => void navigate({ page })}><Icon size={20}/><span>{page === 'home' ? 'Главная' : label}</span></button>)}
        <button className={menu.slice(4).some(item => item.page === route.page) ? 'selected' : ''} onClick={() => more(true)}><Menu size={20}/><span>Ещё</span></button>
      </nav>
    </div>
    {moreOpen && <Modal title={`Разделы ${BRAND.name}`} close={() => more(false)}>
      {menu.slice(4).map(({ page,label,icon }) => <Row key={page} title={label} icon={icon}
        onClick={() => void navigate({ page }).then(success => { if (success) more(false); })}/>)}
    </Modal>}
    {searchOpen && <GlobalSearch close={() => search(false)}/>}
    {quickOpen && <Modal title="Создать запись" close={() => quick(false)}>
      {menu.filter(item => ['notes','reminders','projects','ideas','knowledge'].includes(item.page)).map(item =>
        <Row title={item.label} icon={item.icon} key={item.page} onClick={() => {
          void navigate({ page:item.page,create:true }).then(success => { if (success) quick(false); });
        }}/>)}
    </Modal>}
    {toast && <div ref={banner} popover="manual" role={toast.error ? 'alert' : 'status'} className={`toast ${toast.error ? 'toast-error' : ''}`}>
      <ShieldCheck size={19}/><span>{toast.message}</span><button className="icon-button" aria-label="Закрыть сообщение" onClick={() => setToast(undefined)}><X size={17}/></button>
    </div>}
  </UIContext.Provider>;
}

function GlobalSearch({ close }: { close: () => void }) {
  const [text, setText] = useState('');
  const [query, setQuery] = useState('');
  const { navigate } = useUI();
  useEffect(() => { const timer = window.setTimeout(() => setQuery(text), 140); return () => clearTimeout(timer); }, [text]);
  const found = useData(query, () => query.trim()
    ? api('documents',{ kind:'knowledge',state:'active',query }) : Promise.resolve([]));
  return <Modal title="Поиск по базе знаний" close={close} wide>
    <label className="search-field modal-search"><Search size={18}/><input value={text} maxLength={200} autoFocus aria-label="Запрос по базе знаний"
      placeholder="Название, текст, категория или тег" onChange={e => setText(e.target.value)}/></label>
    {found.error && <Failure message={found.error} retry={found.reload}/>}
    {!query.trim() && <Empty icon={BookOpen} title="Введите поисковый запрос"/>}
    {query.trim() && found.data?.length === 0 && <Empty title="Ничего не найдено"/>}
    {!!query.trim() && found.data?.slice(0,30).map(item => <Row key={item.id} icon={BookOpen} title={item.title}
      subtitle={item.body || item.category} onClick={() => void navigate({ page:'knowledge',id:item.id,query }).then(success => { if (success) close(); })}/>)}
    {found.data && found.data.length > 30 && <button className="button" onClick={() =>
      void navigate({ page:'knowledge',query }).then(success => { if (success) close(); })}>Все результаты</button>}
  </Modal>;
}
