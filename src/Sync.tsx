import { useEffect, useRef, useState } from 'react';
import { CheckCircle2, ClipboardCopy, Globe, Laptop, Link2, QrCode, RefreshCcw, ScanLine, Shield, Smartphone, Wifi } from 'lucide-react';
import { api, type PairCode, type SyncConfirmation, type SyncConflict } from './api';
import { BRAND } from './brand';
import { Badge, Failure, Field, Form, Modal, PageHead, PanelTitle, timeText, useData, useRun, useUI } from './ui';

export function SyncView() {
  const { mobile } = useUI();
  return <>
    <PageHead title="Синхронизация" subtitle="Обмен записями и вложениями между компьютером и Android"/>
    {mobile ? <PhoneLink/> : <DesktopLink/>}
  </>;
}

function DesktopLink() {
  const { revision, notice, guard } = useUI();
  const { busy, run } = useRun();
  const state = useData(revision,() => api('syncStatus',{}));
  const networks = useData(0,() => api('syncNetworks',{}));
  const [method,setMethod] = useState<'local' | 'both' | 'internet'>('local');
  const [address,setAddress] = useState('');
  const [publicUrl,setPublicUrl] = useState<string>();
  const [pair,setPair] = useState<PairCode>();
  const [reset,setReset] = useState(false);
  const secret = useRef<HTMLTextAreaElement>(null);
  useEffect(() => guard(async () => !busy),[guard,busy]);
  const selected = address || networks.data?.[0]?.address || '';
  const externalUrl = publicUrl ?? state.data?.publicUrl ?? '';
  const running = state.data?.running ?? false;
  const needsLan = method !== 'internet';
  const needsInternet = method !== 'local';
  const start = () => void run(async () => {
    if (method === 'local') {
      await api('syncStart',{ address:selected });
    } else {
      await api('syncInternetStart',{ publicUrl:externalUrl.trim() || null, localAddress:method === 'both' ? selected : null });
    }
    state.reload();
  });
  return <>
    {state.error && <Failure message={state.error} retry={state.reload}/>}
    <section className="panel section-panel sync-panel">
      <PanelTitle title="На этом компьютере" icon={Laptop}><Badge tone={running ? 'done' : ''}>{running ? 'Принимает подключения' : 'Выключено'}</Badge></PanelTitle>
      <p className="muted">Во время обмена оставьте {BRAND.name} на ПК открытым на этой вкладке или на главной панели.</p>
      {running ? <div className="sync-actions">
        <button className="button primary" disabled={busy} onClick={() => void run(async () => { setPair(await api('syncCode',{})); })}><QrCode size={17}/>Показать QR</button>
        <button className="button" disabled={busy} onClick={() => void run(async () => { await api('syncStop',{}); setPair(undefined); state.reload(); })}>Остановить</button>
      </div> : <>
        <Field label="Подключение">
          <select value={method} disabled={busy} onChange={event => setMethod(event.target.value as typeof method)}>
            <option value="local">Домашняя сеть</option>
            <option value="both">Дома и через интернет</option>
            <option value="internet">Через интернет</option>
          </select>
        </Field>
        {needsLan && <>
          <p className="muted">{method === 'both'
            ? 'Один QR. Дома телефон сначала подключается к ПК напрямую. В другой сети используется интернет.'
            : 'Подключите оба устройства к одному роутеру.'}</p>
          {networks.error && <Failure message={networks.error} retry={networks.reload}/>}
          {networks.data && !networks.data.length && <p className="muted">Для домашней синхронизации нужен частный IPv4-адрес.</p>}
          <div className="sync-actions">
            {networks.data && networks.data.length > 0 && <Field label="Частная сеть">
              <select value={selected} disabled={busy} onChange={event => setAddress(event.target.value)}>
                {networks.data.map(entry => <option key={entry.address} value={entry.address}>{entry.name} · {entry.address}</option>)}
              </select>
            </Field>}
            <button className="button quiet" disabled={busy} onClick={networks.reload}>Обновить список сетей</button>
          </div>
        </>}
        {needsInternet && <>
          <Field label="Свой HTTPS-адрес туннеля">
            <input type="url" value={externalUrl} disabled={busy} onChange={event => setPublicUrl(event.target.value)}
              placeholder="https://nexus.example.com" autoComplete="off"/>
          </Field>
          <p className="muted">С пустым полем {BRAND.name} создаст временный адрес Cloudflare. После следующего включения потребуется новый QR.</p>
        </>}
        <div className="sync-actions">
          <button className="button primary" disabled={busy || !state.data || (needsLan && !selected)} onClick={start}>
            {needsInternet ? <Globe size={17}/> : <Wifi size={17}/>}
            {busy ? 'Включаем…' : method === 'both' ? 'Включить оба подключения' : needsInternet ? 'Включить интернет-доступ' : 'Разрешить подключения'}
          </button>
        </div>
      </>}
      {running && state.data?.address && <p className="sync-address"><Shield size={15}/>{state.data.internet ? state.data.address : `${state.data.address}:42657`}</p>}
      {running && state.data?.internet && state.data.localAddress && <p className="sync-address"><Wifi size={15}/>Дома {state.data.localAddress}:42657</p>}
      {state.data?.lastSync && <p className="muted">Последний обмен {timeText(state.data.lastSync)}</p>}
    </section>
    <section className="panel section-panel">
      <PanelTitle title="Код подключения" icon={Link2}/>
      <p className="muted">Сканируйте QR из раздела «Синхронизация» в {BRAND.name} на Android. Смена кода отзывает доступ по предыдущему коду.</p>
      <button className="button small sync-margin" disabled={busy} onClick={() => setReset(true)}>Сменить код</button>
    </section>
    {pair && <Modal title="Подключение Android" close={() => setPair(undefined)}>
      <div className="qr-panel"><img src={pair.qr} alt={`QR-код подключения Android к ${BRAND.name}`}/>
        <p>На телефоне откройте «Ещё» → «Синхронизация» → «Сканировать QR».</p>
        <textarea ref={secret} value={pair.code} readOnly aria-label="Код подключения" rows={2}/>
        <button className="button" onClick={() => {
          secret.current?.select();
          if (document.execCommand('copy')) notice('Код скопирован');
        }}><ClipboardCopy size={16}/>Скопировать код</button>
      </div>
    </Modal>}
    {reset && <Modal title="Смена кода подключения" close={() => setReset(false)}>
      <Form close={() => setReset(false)} busy={busy} submit="Сменить код" onSubmit={() => void run(async () => {
        await api('syncReset',{}); setPair(undefined); setReset(false); state.reload(); notice('Приём остановлен. При следующем включении будет новый код.');
      })}><p>Подключите телефон заново после смены кода.</p></Form>
    </Modal>}
  </>;
}

function PhoneLink() {
  const { revision, notice, guard, changed } = useUI();
  const { busy, run } = useRun();
  const status = useData(revision,() => api('syncStatus',{}));
  const [code,setCode] = useState('');
  const [pasting,setPasting] = useState(false);
  const [conflict,setConflict] = useState<SyncConflict>();
  useEffect(() => guard(async () => !busy),[guard,busy]);
  const exchange = async (confirm: SyncConfirmation | null) => {
    const result = await api('syncRun',{ confirm });
    if (result.status === 'conflict') setConflict(result);
    else {
      setConflict(undefined); status.reload(); changed();
      notice(result.via === 'local' ? 'Синхронизировано по домашней сети' : 'Синхронизировано через интернет');
    }
  };
  const pair = async (value: string) => {
    await api('syncPair',{ code:value });
    setPasting(false); setCode(''); status.reload();
    await exchange(null);
  };
  return <>
    {status.error && <Failure message={status.error} retry={status.reload}/>}
    <section className="panel section-panel sync-panel">
      <PanelTitle title="Компьютер" icon={Smartphone}>
        {status.data?.paired && <Badge tone="done"><CheckCircle2 size={14}/>Код сохранён</Badge>}
      </PanelTitle>
      {status.data?.address ? <p className="sync-address"><Shield size={15}/>{status.data.internet
        ? status.data.localAddress ? 'Дома и через интернет' : 'Через интернет'
        : `${status.data.address}:42657`}</p>
        : <p className="muted">Включите подключения в {BRAND.name} на компьютере и откройте QR-код.</p>}
      {status.data?.lastSync && <p className="muted">Последний обмен {timeText(status.data.lastSync)}</p>}
      <div className="sync-actions">
        {status.data?.paired && <button className="button primary" disabled={busy} onClick={() => void run(() => exchange(null))}>
          <RefreshCcw size={17}/>{busy ? 'Обмен…' : 'Синхронизировать'}
        </button>}
        <button className={`button ${!status.data?.paired ? 'primary' : ''}`} disabled={busy} onClick={() => void run(async () => {
          const value = await api('syncScan',{}); if (value) await pair(value);
        })}><ScanLine size={17}/>Сканировать QR</button>
        <button className="button" disabled={busy} onClick={() => setPasting(true)}>Ввести код</button>
        {status.data?.paired && <button className="button quiet" disabled={busy} onClick={() => void run(async () => {
          await api('syncForget',{}); setConflict(undefined); status.reload();
        })}>Отключить</button>}
      </div>
    </section>
    {pasting && <Modal title="Код с компьютера" close={() => setPasting(false)}>
      <Form submit="Подключить" busy={busy} close={() => setPasting(false)} onSubmit={() => void run(() => pair(code))}>
        <Field label="Код подключения"><textarea required rows={4} value={code} onChange={e => setCode(e.target.value)}
          autoCapitalize="off" autoCorrect="off" spellCheck={false}/></Field>
      </Form>
    </Modal>}
    {conflict && <Modal title="Правки на обоих устройствах" close={() => { if (!busy) setConflict(undefined); }} wide>
      <p>Выберите версию спорных полей. Остальные правки объединятся, а перед обменом на каждом устройстве сохранится резервная копия.</p>
      <div className="conflicts">{conflict.entries.map((entry,index) => <section key={index}>
        <strong>{entry.table} · {entry.title}</strong><p className="muted">{entry.field}</p>
        <div className="conflict-values"><div><small>ПК</small><p>{entry.pc}</p></div><div><small>Телефон</small><p>{entry.phone}</p></div></div>
      </section>)}</div>
      <div className="sync-actions">
        <button className="button" disabled={busy} onClick={() => void run(() => exchange({ fingerprint:conflict.fingerprint,choice:'pc' }))}>Выбрать правки ПК</button>
        <button className="button" disabled={busy} onClick={() => void run(() => exchange({ fingerprint:conflict.fingerprint,choice:'phone' }))}>Выбрать правки телефона</button>
      </div>
    </Modal>}
  </>;
}
