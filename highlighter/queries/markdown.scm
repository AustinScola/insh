; What each piece of markdown is.
;
; NOTE: The grammar's own query captures names such as text.title, which mean nothing here, so this
; one is written for the names which do. Only the blocks are parsed, so emphasis, links and code
; inside a line are left plain.

(atx_heading) @keyword

(setext_heading
  (paragraph) @keyword)

[
  (atx_h1_marker)
  (atx_h2_marker)
  (atx_h3_marker)
  (atx_h4_marker)
  (atx_h5_marker)
  (atx_h6_marker)
  (setext_h1_underline)
  (setext_h2_underline)
  (thematic_break)
  (block_quote_marker)
  (list_marker_plus)
  (list_marker_minus)
  (list_marker_star)
  (list_marker_dot)
  (list_marker_parenthesis)
  (task_list_marker_checked)
  (task_list_marker_unchecked)
] @punctuation.special

[
  (indented_code_block)
  (code_fence_content)
] @string

(fenced_code_block_delimiter) @punctuation.delimiter

(info_string) @attribute

(link_label) @label

(link_destination) @string.special

(link_title) @string

[
  (minus_metadata)
  (plus_metadata)
  (html_block)
] @comment

[
  "|"
  (pipe_table_delimiter_row)
] @punctuation.delimiter

(backslash_escape) @string.escape
