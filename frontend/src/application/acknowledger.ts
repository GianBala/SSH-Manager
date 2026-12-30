/** Agrupa as confirmações de desenho, para não haver uma chamada por bloco recebido. */
export function createAcknowledger(send: (bytes: number) => void, batch = 64 * 1024) {
  let pending = 0;
  let scheduled = false;
  const flush = () => {
    scheduled = false;
    if (pending === 0) return;
    const bytes = pending;
    pending = 0;
    send(bytes);
  };
  return (bytes: number) => {
    pending += bytes;
    if (pending >= batch) flush();
    else if (!scheduled) {
      scheduled = true;
      setTimeout(flush, 50);
    }
  };
}
