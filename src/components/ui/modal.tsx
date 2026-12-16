import { useEffect, useRef } from "react";

/** A `<dialog>` over the whole popup for as long as it is rendered: what is
 *  behind it takes no press, and the popup leaves the keys to it (popup.tsx
 *  asks for whatever is modal). Escape closes it, and `onClose` is told. */
export function Modal(props: React.ComponentProps<"dialog">): React.JSX.Element {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    ref.current?.showModal();
  }, []);
  return <dialog {...props} ref={ref} />;
}
