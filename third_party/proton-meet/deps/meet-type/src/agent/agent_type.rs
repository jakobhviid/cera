#[derive(Debug, PartialEq)]
#[repr(u8)]
pub enum AgentType {
    SttAgent = 1,
}

#[test]
fn test_stt_agent_value() {
    assert_eq!(AgentType::SttAgent as u8, 1_u8);
}
