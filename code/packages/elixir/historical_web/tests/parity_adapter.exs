alias CodingAdventures.HistoricalWeb, as: Web

defmodule HistoricalWebParityAdapter do
  def tree(doc) do
    walk = fn walk, index ->
      node = Web.node_at(doc, index) || raise("node index outside arena")

      if node.kind == :text do
        node.text
      else
        attrs =
          if node.attribute_count == 0 do
            %{}
          else
            Enum.reduce(
              node.first_attribute_index..(node.first_attribute_index + node.attribute_count - 1),
              %{},
              fn i, acc ->
                attr = Web.attribute_at(doc, i) || raise("attribute index outside arena")
                Map.put(acc, attr.name, if(is_nil(attr.value), do: :null, else: attr.value))
              end
            )
          end

        children =
          Stream.iterate(node.first_child_index, fn i ->
            (Web.node_at(doc, i) || %{next_sibling_index: -1}).next_sibling_index
          end)
          |> Enum.take_while(&(&1 != -1))
          |> Enum.map(&walk.(walk, &1))

        %{"tag" => node.tag, "attributes" => attrs, "children" => children}
      end
    end

    Stream.iterate(Web.first_root(doc), fn i ->
      (Web.node_at(doc, i) || %{next_sibling_index: -1}).next_sibling_index
    end)
    |> Enum.take_while(&(&1 != -1))
    |> Enum.map(&walk.(walk, &1))
  end
end

IO.stream(:stdio, :line)
|> Enum.each(fn line ->
  source = line |> String.trim() |> Base.decode16!(case: :lower)
  result = source |> Web.parse_html_tags_1992() |> HistoricalWebParityAdapter.tree()
  IO.puts(:json.encode(result))
end)
