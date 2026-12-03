import { createContext, useCallback, useContext, useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { AlertCircle, ArrowRight, Check, Download, FolderOpen, Paperclip, Trash2, X, type LucideIcon } from 'lucide-react';
import { api, type Attachment, type Owner, type Priority, type ProjectStatus, type Repeat, type Route, type TaskStatus } from './api';

interface WorkspaceUI {
  route: Route;
  mobile: boolean;
  navigate: (route: Route) => Promise<boolean>;
  notice: (message: string, error?: boolean) => void;
  guard: (fn: () => Promise<boolean>) => () => void;
  changed: () => void;
  revision: number;
  reminderRevision: number;
}

export const UIContext = createContext<WorkspaceUI | null>(null);
export const useUI = () => {
  const value = useContext(UIContext);
  if (!value) throw new Error('WorkspaceUI is missing');
  return value;
};

export function useData<T>(key: string | number, load: () => Promise<T>) {
  const latest = useRef(load);
  latest.current = load;
  const [data, setData] = useState<T>();
  const [error, setError] = useState('');
  const [counter, count] = useState(0);
  const reload = useCallback(() => count(n => n + 1), []);
  useEffect(() => {
    let alive = true;
    setError('');
    latest.current().then(value => { if (alive) setData(value); })
      .catch(err => { if (alive) setError(String(err)); });
    return () => { alive = false; };
  }, [key, counter]);
  return { data, setData, error, reload };
}

export function useRun() {
  const { notice } = useUI();
  const [busy, setBusy] = useState(false);
  const inProgress = useRef(false);
  const run = async (action: () => Promise<void>) => {
    if (inProgress.current) return;
    inProgress.current = true;
    setBusy(true);
    try { await action(); }
    catch (error) { notice(String(error), true); }
    finally { inProgress.current = false; setBusy(false); }
  };
  return { busy, run };
}

export const priorityNames: Record<Priority, string> = { low: 'Низкий', normal: 'Обычный', high: 'Высокий', urgent: 'Срочный' };
export const projectStatus: Record<ProjectStatus, string> = { planned: 'В планах', active: 'В работе', paused: 'На паузе', done: 'Завершён' };
export const taskStatus: Record<TaskStatus, string> = { todo: 'К выполнению', doing: 'В работе', done: 'Готово' };
export const repeatNames: Record<Repeat, string> = { once: 'Один раз', daily: 'Каждый день', weekly: 'Каждую неделю', monthly: 'Каждый месяц', interval: 'Свой интервал' };

export const dateText = (timestamp: number | null) => timestamp === null ? 'Без срока' :
  new Intl.DateTimeFormat('ru', { day: 'numeric', month: 'short', year: 'numeric' }).format(timestamp);
export const timeText = (timestamp: number | null) => timestamp === null ? 'Выполнено' :
  new Intl.DateTimeFormat('ru', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }).format(timestamp);

export function dateInput(timestamp: number | null) {
  if (timestamp === null) return '';
  const date = new Date(timestamp);
  return new Date(date.valueOf() - date.getTimezoneOffset() * 60_000).toISOString().slice(0,16);
}

export function readDate(value: string) {
  if (!value) return null;
  const time = new Date(value).valueOf();
  return Number.isFinite(time) ? time : null;
}

export function PageHead({ title, subtitle, children }: { title: string; subtitle?: string; children?: ReactNode }) {
  return <header className="page-head"><div><h1>{title}</h1>{subtitle && <p>{subtitle}</p>}</div>
    {children && <div className="actions">{children}</div>}
  </header>;
}

export function Empty({ icon: Icon, title, children }: { icon?: LucideIcon; title: string; children?: ReactNode }) {
  return <div className="empty">{Icon && <Icon size={24} />}<strong>{title}</strong>{children && <div>{children}</div>}</div>;
}

export function Failure({ message, retry }: { message: string; retry?: () => void }) {
  return <div className="error-panel" role="alert"><AlertCircle size={17}/><span>{message}</span>
    {retry && <button type="button" className="button quiet" onClick={retry}>Повторить</button>}
  </div>;
}

export function PanelTitle({ title, icon: Icon, children }: { title: string; icon?: LucideIcon; children?: ReactNode }) {
  return <div className="panel-title"><h2>{Icon && <Icon size={17}/>} {title}</h2>{children}</div>;
}

export function Row({ icon: Icon, title, subtitle, end, onClick }: {
  icon?: LucideIcon; title: string; subtitle?: string; end?: ReactNode; onClick: () => void;
}) {
  return <button type="button" className="data-row" onClick={onClick}>
    {Icon && <span className="row-icon"><Icon size={16}/></span>}
    <span className="row-copy"><strong>{title}</strong>{subtitle && <small>{subtitle}</small>}</span>
    {end && <span className="row-end">{end}</span>}
    <ArrowRight className="row-arrow" size={14}/>
  </button>;
}

export function Badge({ children, tone = '' }: { children: ReactNode; tone?: string }) {
  return <span className={`badge ${tone}`}>{children}</span>;
}

export function Field({ label, children }: { label: string; children: ReactNode }) {
  return <label className="field"><span>{label}</span>{children}</label>;
}

export function OptionList<T extends string>({ value, choices, onChange }: {
  value: T; choices: Record<T, string>; onChange: (value: T) => void;
}) {
  return <select value={value} onChange={event => onChange(event.target.value as T)}>
    {Object.entries<string>(choices).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
  </select>;
}

export function Modal({ title, close, children, wide = false }: {
  title: string; close: () => void; children: ReactNode; wide?: boolean;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const node = dialog.current;
    if (node && !node.open) {
      node.showModal();
      node.querySelector<HTMLElement>('input:not([type="checkbox"]):not([type="radio"])')?.focus({ preventScroll:true });
    }
    return () => { if (node?.open) node.close(); };
  }, []);
  return <dialog ref={dialog} className={wide ? 'modal modal-wide' : 'modal'} aria-label={title}
    onCancel={event => { event.preventDefault(); close(); }}>
    <header><h2>{title}</h2><button type="button" className="icon-button" aria-label="Закрыть диалог" onClick={close}><X size={19}/></button></header>
    <div className="modal-body">{children}</div>
  </dialog>;
}

export function Form({ children, onSubmit, close, busy, submit = 'Сохранить' }: {
  children: ReactNode; onSubmit: () => void; close: () => void; busy: boolean; submit?: string;
}) {
  const save = (event: FormEvent<HTMLFormElement>) => { event.preventDefault(); onSubmit(); };
  return <form className="entity-form" onSubmit={save}>
    {children}
    <div className="form-actions">
      <button type="button" className="button quiet" onClick={close} disabled={busy}>Отмена</button>
      <button className="button primary" disabled={busy}><Check size={16}/>{busy ? 'Сохраняем…' : submit}</button>
    </div>
  </form>;
}

export function formatSize(size: number) {
  if (size < 1024) return `${size} Б`;
  if (size < 1024 * 1024) return `${(size / 1024).toFixed(1)} КБ`;
  return `${(size / 1024 / 1024).toFixed(1)} МБ`;
}

export function Attachments({ owner, editable, embed }: {
  owner: Owner; editable: boolean; embed?: (attachment: Attachment) => void;
}) {
  const { notice } = useUI();
  const { data, error, reload } = useData(`${owner.kind}-${owner.id}`, () => api('attachments', { owner }));
  const { busy, run } = useRun();
  return <section className="attachment-panel">
    <PanelTitle title="Вложения" icon={Paperclip}>
      {editable && <button type="button" className="button small" disabled={busy} onClick={() => void run(async () => {
        if (await api('addAttachment',{ owner })) reload();
      })}>Прикрепить файл</button>}
    </PanelTitle>
    {error && <Failure message={error} retry={reload}/>}
    {data?.length === 0 && <p className="muted">Вложений пока нет.</p>}
    {data?.map(item => <div className="attachment-row" key={item.id}>
      <Paperclip size={15}/><span className="truncate" title={item.name}>{item.name}</span><small>{formatSize(item.size)}</small>
      {editable && embed && /\.(png|jpe?g|gif|webp)$/i.test(item.name) &&
        <button type="button" className="button quiet small" onClick={() => embed(item)}>Вставить</button>}
      <button type="button" className="icon-button" title="Сохранить вложение" aria-label={`Сохранить ${item.name}`} disabled={busy}
        onClick={() => void run(async () => { if (await api('saveAttachment',{ id: item.id })) notice('Вложение сохранено'); })}><Download size={15}/></button>
      {editable && <button type="button" className="icon-button danger" title="Удалить вложение" aria-label={`Удалить ${item.name}`} disabled={busy}
        onClick={() => { if (window.confirm(`Удалить вложение «${item.name}»?`)) void run(async () => {
          await api('removeAttachment',{ id: item.id }); reload();
        }); }}><Trash2 size={15}/></button>}
    </div>)}
  </section>;
}

export function LinkedChoice({ value, onChange, entries, none = 'Без связи' }: {
  value: number | null; onChange: (value: number | null) => void; entries: { id: number; title: string }[]; none?: string;
}) {
  return <select value={value ?? ''} onChange={e => onChange(e.target.value ? Number(e.target.value) : null)}>
    <option value="">{none}</option>
    {value !== null && !entries.some(entry => entry.id === value) && <option value={value}>Архивная запись #{value}</option>}
    {entries.map(entry => <option key={entry.id} value={entry.id}>{entry.title}</option>)}
  </select>;
}

export function RevealFolder() {
  const { busy, run } = useRun();
  return <button className="button" disabled={busy} onClick={() => void run(async () => { await api('revealData',{}); })}>
    <FolderOpen size={16}/>Открыть папку
  </button>;
}
