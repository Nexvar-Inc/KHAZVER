import {
  Activity, AlarmClock, ArrowRight, Bell, CalendarDays, FileText, FolderKanban, Lightbulb, Plus, TriangleAlert,
} from 'lucide-react';
import { BRAND } from './brand';
import { api, type Activity as JournalActivity, type Page } from './api';
import { RuneSwitch } from './RuneSwitch';
import type { RuneTheme } from './runeTheme';
import { Empty, Failure, PageHead, PanelTitle, Row, timeText, useData, useUI } from './ui';

const activityPage: Record<JournalActivity['entity'], Page> = {
  note: 'notes', knowledge: 'knowledge', project: 'projects', idea: 'ideas', reminder: 'reminders',
};

export function DashboardView({ rune, onRuneChange }: { rune: RuneTheme; onRuneChange: (rune: RuneTheme) => void }) {
  const { navigate, revision, reminderRevision } = useUI();
  const { data, error, reload } = useData(`${revision}-${reminderRevision}`, () => api('dashboard',{}));
  const stats = [
    { title: 'Активные проекты', value: data?.activeProjects, icon: FolderKanban, page: 'projects' },
    { title: 'Заметки', value: data?.notes, icon: FileText, page: 'notes' },
    { title: 'Ближайшие напоминания', value: data?.upcomingCount, icon: Bell, page: 'reminders' },
    { title: 'Просроченные задачи', value: data?.overdueCount, icon: TriangleAlert, page: 'projects' },
  ] as const;
  const quick = [
    { title: 'Создать заметку', icon: FileText, page: 'notes' },
    { title: 'Создать напоминание', icon: Bell, page: 'reminders' },
    { title: 'Создать проект', icon: FolderKanban, page: 'projects' },
    { title: 'Записать идею', icon: Lightbulb, page: 'ideas' },
  ] as const;
  const today = new Intl.DateTimeFormat('ru', { weekday: 'long', day: 'numeric', month: 'long' }).format(new Date());
  return <>
    <PageHead title="Главная панель">
      <span className="date-chip"><CalendarDays size={16}/>
        {today.charAt(0).toLocaleUpperCase('ru') + today.slice(1)}
      </span>
    </PageHead>
    <section className="dashboard-hero" aria-label={BRAND.name}>
      <RuneSwitch rune={rune} onChange={onRuneChange}/>
      <div className="hero-copy">
        <div className="hero-mark">{BRAND.name}</div>
        <p>{BRAND.subtitle}</p>
        <p className="hero-motto">{BRAND.motto}</p>
      </div>
    </section>
    {error && <Failure message={error} retry={reload}/>}
    <div className="metrics">
      {stats.map(({ title, value, icon: Icon, page }) => <button className="metric" key={title} onClick={() => void navigate({ page })}>
        <div className="metric-top"><span className="metric-icon"><Icon size={18}/></span><ArrowRight size={15}/></div>
        <strong>{value ?? '—'}</strong><span>{title}</span>
      </button>)}
    </div>
    <section className="quick-section">
      <PanelTitle title="Быстрые действия"/>
      <div className="quick-grid">{quick.map(({ title, icon: Icon, page }) => <button key={page} className="quick-button"
        onClick={() => void navigate({ page, create: true })}><Icon size={17}/><span>{title}</span><Plus size={15}/></button>)}</div>
    </section>
    <div className="dashboard-grid">
      <section className="panel">
        <PanelTitle title="Ближайшие напоминания" icon={Bell}>
          <button className="icon-button" aria-label="Все напоминания" title="Все напоминания" onClick={() => void navigate({ page: 'reminders' })}><ArrowRight size={16}/></button>
        </PanelTitle>
        {data?.upcoming.length ? data.upcoming.map(item => <Row key={item.id} title={item.title} icon={AlarmClock}
          subtitle={timeText(item.nextAt)} onClick={() => void navigate({ page: 'reminders', id: item.id })}/>) :
          <Empty title={data ? 'Напоминаний пока нет' : 'Загрузка…'}/>}
      </section>
      <section className="panel">
        <PanelTitle title="Последние изменения" icon={Activity}/>
        {data?.activity.length ? data.activity.map(item => <Row key={item.id} title={item.title}
          subtitle={`${item.action} · ${timeText(item.at)}`}
          onClick={() => void navigate({ page: activityPage[item.entity], id: item.entityId })}/>) :
          <Empty title={data ? 'Ваши изменения появятся здесь' : 'Загрузка…'}/>}
      </section>
      <section className="panel">
        <PanelTitle title="Просроченные задачи" icon={TriangleAlert}/>
        {data?.overdue.length ? data.overdue.map(item => <Row key={item.id} icon={FolderKanban} title={item.title}
          subtitle={`${item.projectTitle} · ${timeText(item.dueAt)}`}
          onClick={() => void navigate({ page: 'projects', id: item.projectId, task: item.id })}/>) :
          <Empty title={data ? 'Просроченных задач нет' : 'Загрузка…'}/>}
      </section>
      <section className="panel">
        <PanelTitle title="Новые идеи" icon={Lightbulb}/>
        {data?.newIdeas.length ? data.newIdeas.map(item => <Row key={item.id} title={item.title}
          subtitle={item.category || timeText(item.createdAt)} icon={Lightbulb}
          onClick={() => void navigate({ page: 'ideas', id: item.id })}/>) :
          <Empty title={data ? 'Пока нет записанных идей' : 'Загрузка…'}/>}
      </section>
    </div>
  </>;
}
