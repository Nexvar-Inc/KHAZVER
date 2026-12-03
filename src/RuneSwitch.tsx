import { useLayoutEffect, useRef, type PointerEvent } from 'react';
import { paintRuneTheme, RUNES, type RuneTheme } from './runeTheme';

type Gesture = {
  pointer: number;
  startX: number;
  startY: number;
  width: number;
  axis?: 'horizontal' | 'vertical';
};

export function RuneSwitch({ rune, onChange }: { rune: RuneTheme; onChange: (rune: RuneTheme) => void }) {
  const button = useRef<HTMLButtonElement>(null);
  const gesture = useRef<Gesture | null>(null);
  const progress = useRef(0);
  const frame = useRef<number | null>(null);
  const next = rune === 'zhigler' ? 'alan' : 'zhigler';

  useLayoutEffect(() => {
    progress.current = 0;
    const control = button.current;
    control?.style.removeProperty('--rune-offset');
    control?.style.removeProperty('--rune-swipe');
    return () => {
      if (frame.current !== null) cancelAnimationFrame(frame.current);
      frame.current = null;
      paintRuneTheme(rune);
    };
  }, [rune]);

  function draw(value: number) {
    progress.current = value;
    button.current?.style.setProperty('--rune-offset', `${-value * 100}%`);
    button.current?.style.setProperty('--rune-swipe', String(value));
    paintRuneTheme(rune, value);
  }

  function settle(change: boolean) {
    if (gesture.current || frame.current !== null) return;
    const target = change ? 1 : 0;
    const from = progress.current;
    const finish = () => {
      draw(target);
      frame.current = null;
      if (change) onChange(next);
    };
    if (target === from || window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      finish();
      return;
    }
    const started = performance.now();
    const duration = 160 + 140 * Math.abs(target - from);
    const tick = (now: number) => {
      const elapsed = Math.min(1, (now - started) / duration);
      if (elapsed === 1) {
        finish();
        return;
      }
      draw(from + (target - from) * (1 - (1 - elapsed) ** 3));
      frame.current = requestAnimationFrame(tick);
    };
    frame.current = requestAnimationFrame(tick);
  }

  function begin(event: PointerEvent<HTMLButtonElement>) {
    if (!event.isPrimary || event.button !== 0 || gesture.current || frame.current !== null) return;
    const control = event.currentTarget;
    control.setPointerCapture(event.pointerId);
    gesture.current = {
      pointer: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      width: control.clientWidth,
    };
  }

  function move(event: PointerEvent<HTMLButtonElement>) {
    const active = gesture.current;
    if (!active || active.pointer !== event.pointerId) return;
    const left = active.startX - event.clientX;
    const down = event.clientY - active.startY;
    if (!active.axis && Math.max(Math.abs(left), Math.abs(down)) >= 6) {
      active.axis = Math.abs(left) > Math.abs(down) ? 'horizontal' : 'vertical';
      if (active.axis === 'horizontal') event.currentTarget.setAttribute('data-dragging', '');
    }
    if (active.axis === 'horizontal') {
      draw(Math.min(1, Math.max(0, left / active.width)));
    }
  }

  function end(event: PointerEvent<HTMLButtonElement>) {
    const active = gesture.current;
    if (!active || active.pointer !== event.pointerId) return;
    if (event.type === 'pointerup') move(event);
    gesture.current = null;
    event.currentTarget.removeAttribute('data-dragging');
    settle(event.type === 'pointerup' && progress.current >= .28);
  }

  return <button type="button" ref={button} className="hero-rune" aria-label={`Руна ${RUNES[rune].name}. Сменить цветовую тему`}
    onPointerDown={begin} onPointerMove={move} onPointerUp={end} onPointerCancel={end} onLostPointerCapture={end}
    onClick={event => { if (event.detail === 0) settle(true); }}
    onKeyDown={event => {
      if (event.key === 'ArrowLeft' && !event.repeat) {
        event.preventDefault();
        settle(true);
      }
    }}>
    <img src={RUNES[rune].image} alt="" draggable={false}/>
    <img src={RUNES[next].image} alt="" draggable={false}/>
  </button>;
}
