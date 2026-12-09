/** A field under its label: the label's text, small and quiet, above what it
 *  names. A `<label>`, so that a click on the text reaches the field — or a
 *  plain block (`as="div"`) for what is only shown to read, which has
 *  nothing to reach. */
export function Labelled({
  label,
  as: Tag = "label",
  children,
}: {
  label: string;
  as?: "label" | "div";
  children: React.ReactNode;
}): React.JSX.Element {
  return (
    <Tag className="flex flex-col gap-1.5">
      <span className="text-xs font-medium text-muted-foreground">{label}</span>
      {children}
    </Tag>
  );
}
