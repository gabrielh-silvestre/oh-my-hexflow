import { memo, type CSSProperties } from "react";
import { Handle, Position, type NodeProps } from "@xyflow/react";
import {
  shapeClass,
  typeColorToken,
  type RecordFlowNode,
} from "./adapter";

export const RecordNode = memo(function RecordNode({
  data,
}: NodeProps<RecordFlowNode>) {
  const {
    record,
    selected,
    highlighted,
    isCenter,
    centerLabel,
    box,
    onSelect,
  } = data;

  return (
    <div
      className={`graph-rf-node${record.dimmed ? " dimmed" : ""}`}
      style={{ width: `${box.w}px`, height: `${box.h}px` }}
    >
      <Handle
        type="target"
        position={Position.Left}
        className="graph-rf-handle"
        isConnectable={false}
      />
      <button
        type="button"
        data-testid={`graph-node-${record.id}`}
        className={`graph-node-btn ${shapeClass(record.type)}${
          selected ? " selected" : ""
        }${highlighted ? " highlighted" : ""}`}
        style={
          {
            "--node-color": typeColorToken(record.type),
            width: `${box.w}px`,
            height: `${box.h}px`,
          } as CSSProperties
        }
        onClick={() => onSelect(record.id)}
        aria-label={record.title ?? record.id}
        title={record.title ?? record.id}
      />
      <Handle
        type="source"
        position={Position.Right}
        className="graph-rf-handle"
        isConnectable={false}
      />
      {isCenter && centerLabel && (
        <div className="graph-rf-center-label">
          {centerLabel.length > 34
            ? `${centerLabel.slice(0, 33)}…`
            : centerLabel}
        </div>
      )}
    </div>
  );
});
