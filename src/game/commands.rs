use valence::prelude::Client;
use valence::protocol::packets::play::command_tree_s2c::{Node, NodeData, Parser, StringArg};
use valence::protocol::packets::play::CommandTreeS2c;
use valence::protocol::{VarInt, WritePacket};

pub(super) fn advertise(client: &mut Client) {
    let literal = |name: &str, executable, children| Node {
        data: NodeData::Literal { name: name.into() },
        executable,
        children,
        redirect_node: None,
    };
    client.write_packet(&CommandTreeS2c {
        commands: vec![
            Node {
                data: NodeData::Root,
                executable: false,
                children: vec![VarInt(1), VarInt(2)],
                redirect_node: None,
            },
            literal("shop", true, vec![]),
            literal("buy", false, vec![VarInt(3)]),
            Node {
                data: NodeData::Argument {
                    name: "item".into(),
                    parser: Parser::String(StringArg::SingleWord),
                    suggestion: None,
                },
                executable: true,
                children: vec![],
                redirect_node: None,
            },
        ],
        root_index: VarInt(0),
    });
}
