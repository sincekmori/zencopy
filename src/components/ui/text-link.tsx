import { cn } from "@/lib/utils.ts";

/** A link in running text that does something here rather than lead to a
 *  page of this window: it opens the docs in the system browser, a folder in
 *  the file browser. Underlined like a link, and a button to assistive
 *  technology; a small trailing icon says where it leads. */
export function TextLink({
  className,
  ...props
}: Omit<React.ComponentProps<"button">, "type">): React.JSX.Element {
  return (
    <button
      {...props}
      type="button"
      className={cn(
        "inline-flex items-center gap-0.5 underline underline-offset-2 hover:text-foreground",
        className,
      )}
    />
  );
}
