export interface SnippetDetails {
  name: string;
  /** Uma ou mais linhas. */
  command: string;
}

export interface Snippet extends SnippetDetails {
  id: string;
}
